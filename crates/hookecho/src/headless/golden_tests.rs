use super::gpu::{init_gpu, save_render_image};
use super::*;
use crate::render::RenderResources;
use wxdata::level2::BinnedSweep;

#[test]
fn chasepack_rejects_large_area_using_the_provider_zoom_cap() {
    let error = run_chasepack(35.3, -97.5, 250.0, 18, "usgs-topo").unwrap_err();
    assert!(error.to_string().contains("1012036 tiles"));
}

/// Small so the checked-in golden stays tens of KB.
const GOLDEN_SIZE: u32 = 200;
const GOLDEN: &str = "tests/golden/snapshot_base.png";

#[test]
fn transparent_output_only_changes_clear_alpha() {
    let opaque = background_clear(false);
    let transparent = background_clear(true);
    assert_eq!(
        (opaque.r, opaque.g, opaque.b, opaque.a),
        (0.05, 0.05, 0.08, 1.0)
    );
    assert_eq!(
        (transparent.r, transparent.g, transparent.b, transparent.a),
        (0.05, 0.05, 0.08, 0.0)
    );
}

#[test]
fn output_dimensions_preserve_aspect_and_bound_resources() {
    assert_eq!(clamp_dimensions(1920, 1080), (1920, 1080));
    assert_eq!(clamp_dimensions(10, 9000), (256, 4096));
    assert_eq!(parse_hhmm("23:59"), Some(1439));
    assert_eq!(parse_hhmm("24:00"), None);
    assert_eq!(parse_hhmm("10:60"), None);
}

#[test]
fn archive_selection_supports_europe_without_using_another_day() {
    let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();
    for (site, suffix) in [("DEBO", "DWD"), ("BEWID", "OPERA"), ("TDJT", "TDWR"), ("KTLX", "V06")] {
        let frames = || ["20261104_235500", "20261105_001000", "20261105_000500"].into_iter()
            .map(|time| level2::Identifier::new(format!("{site}{time}_{suffix}"))).collect();
        let selected = select_archive_frame(frames(), day, Some("00:04")).unwrap();
        assert_eq!(selected.name(), format!("{site}20261105_000500_{suffix}"));
        assert_eq!(select_archive_frame(frames(), day, None).unwrap().name(), format!("{site}20261105_001000_{suffix}"));
        assert!(select_archive_frame(frames(), day, Some("24:00")).is_err());
    }
    let borrowed = vec![level2::Identifier::new("BEWID20261104_235500_OPERA".into())];
    assert!(select_archive_frame(borrowed, day, Some("00:00")).is_err());
}

#[test]
fn jpeg_snapshot_accepts_renderer_rgba() {
    let path = std::env::temp_dir().join(format!("hookecho-{}.jpg", std::process::id()));
    save_render_image(path.to_str().unwrap(), &[255, 0, 0, 255], 1, 1).unwrap();
    assert_eq!(image::open(&path).unwrap().width(), 1);
    std::fs::remove_file(path).unwrap();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn webp_snapshot_accepts_renderer_rgba() {
    let path = std::env::temp_dir().join(format!("hookecho-{}.webp", std::process::id()));
    save_render_image(path.to_str().unwrap(), &[255, 0, 0, 255], 1, 1).unwrap();
    assert_eq!(image::open(&path).unwrap().width(), 1);
    std::fs::remove_file(path).unwrap();
}

/// A deterministic synthetic sweep: a 90° wedge plus three range rings.
fn synthetic_sweep() -> BinnedSweep {
    let (az_bins, gate_count) = (360usize, 200usize);
    let mut data = vec![0u8; az_bins * gate_count];
    for az in 0..az_bins {
        for g in 0..gate_count {
            // Raw 0/1 are "no data"; 2..=255 map across value_min..value_max.
            let v = if (45..135).contains(&az) {
                // Wedge: ramp outward so the colormap is exercised end to end.
                2 + (g * 253 / gate_count) as u8
            } else if g % 50 < 3 {
                120
            } else {
                0
            };
            data[az * gate_count + g] = v;
        }
    }
    BinnedSweep {
        data16: None,
        moment: Moment::Reflectivity,
        az_bins,
        gate_count,
        data,
        first_gate_km: 2.125,
        gate_interval_km: 0.25,
        radar_lat: 35.0,
        radar_lon: -97.0,
        elevation_deg: 0.5,
        value_min: -32.0,
        value_max: 95.0,
    }
}


fn performance_callback(
    sweep: &BinnedSweep,
    table: &crate::colormap::ColorTable,
    camera: Camera,
    smooth: bool,
) -> MapCallback {
    let (center, scale) =
        camera.world_to_clip_uniform((GOLDEN_SIZE as f32, GOLDEN_SIZE as f32));
    MapCallback {
        pane: 0,
        retain_only_pane: None, live_pane_count: None,
        radar_preload: None,
        field_paint: None,
        camera_center: center,
        camera_scale: scale,
        globe: camera.globe_uniform((GOLDEN_SIZE as f32, GOLDEN_SIZE as f32)),
        planar: camera.planar_uniform((GOLDEN_SIZE as f32, GOLDEN_SIZE as f32)),
        world_per_pixel: camera.world_per_pixel() as f32,
        basemap_key: 0,
        vector_over_raster: false,
        new_tiles: Vec::new(),
        visible: Vec::new(),
        radar_upload: Some(crate::app::to_upload(
            sweep, table, None, smooth, None, None, false,
        )),
        radar_relief: 1.0,
        radar_surface: false,
        draw_radar: true,
        overlay_upload: None,
        draw_overlay: false,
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
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_sparkradar_matches_authored_colors_on_both_targets() {
    use crate::render::FieldLayer;
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (device, queue, _) = init_gpu(&rt).expect("no wgpu adapter");
    let mut sweep = synthetic_sweep();
    let table = crate::colormap::builtin_alt(Moment::Reflectivity, "SparkRadar").unwrap();
    let camera = Camera::at_lonlat(-96.7, 35.0, 9.0);
    let grid = wxdata::mrms::MrmsField {
        nx: 2, ny: 2, values: vec![0.0; 4],
        lon_west: -98.0, lon_east: -95.0, lat_north: 36.0, lat_south: 34.0,
        time: chrono::DateTime::UNIX_EPOCH,
    };
    let lut = crate::colormap::bake_lut(&table, (sweep.value_min, sweep.value_max), None);
    let mut mismatches = Vec::new();
    for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb] {
        let mut resources = RenderResources::new(&device, format);
        let target = new_target(&device, format, GOLDEN_SIZE);
        let view = target.create_view(&Default::default());
        // Original fractional stops interpolated at 16.19 and 30.25 dBZ.
        for (raw, expected) in [(98, [1, 93, 19, 255]), (126, [255, 127, 0, 255])] {
            sweep.data.fill(raw);
            let mut cb = performance_callback(&sweep, &table, camera, false);
            for mrms in [false, true] {
                if mrms {
                    cb.radar_upload = None;
                    cb.draw_radar = false;
                    let field = crate::app::field_index_upload(&grid, |_| raw, lut.to_vec());
                    cb.field_uploads.push((FieldLayer::Mrms, field));
                    cb.field_draws.push((FieldLayer::Mrms, 1.0));
                }
                resources.render_once(&device, &queue, &view, &cb, wgpu::Color::TRANSPARENT);
                let pixels = read_target(&device, &queue, &target, GOLDEN_SIZE);
                let center = (GOLDEN_SIZE / 2 * (GOLDEN_SIZE + 1) * 4) as usize;
                let pixel = &pixels[center..center + 4];
                if pixel.iter().zip(expected).any(|(a, b)| a.abs_diff(b) > 1) {
                    mismatches.push(format!("MRMS={mrms} {format:?} raw {raw}: {pixel:?} expected {expected:?}"));
                }
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[test]
#[ignore = "gpu"]
fn gpu_volume_respects_palette_color_and_transparency() {
    use crate::render3d::{Volume3dResources, Volume3dUpload, orbit_uniform};
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (device, queue, _) = init_gpu(&rt).expect("no wgpu adapter");
    let uniform = orbit_uniform(30.0, 25.0, 3.0, 1.0, 2, 2, 32, Default::default(), false, &[]);
    // A strong return at index 165 reaches full density in the volume shader.
    let mut upload = Volume3dUpload { n: 2, nz: 2, data: vec![165; 8], lut: vec![0; 256 * 4] };
    for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb] {
        let mut resources = Volume3dResources::new(&device, format);
        let target = new_target(&device, format, 64);
        let view = target.create_view(&Default::default());
        for alpha in [255, 0] {
            upload.lut[165 * 4..166 * 4].copy_from_slice(&[255, 127, 0, alpha]);
            resources.render_once(&device, &queue, &view, &upload, uniform, wgpu::Color::TRANSPARENT);
            let pixels = read_target(&device, &queue, &target, 64);
            let center = (32 * 64 + 32) * 4;
            let pixel = &pixels[center..center + 4];
            let expected = if alpha == 0 { [0; 4] } else { [255, 127, 0, 255] };
            assert!(pixel.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1), "{format:?}: {pixel:?}");
        }
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_warning_overlay_is_pane_local_and_clears_independently() {
    use crate::render::{OverlayUpload, OverlayVertex};
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (device, queue, _) = init_gpu(&rt).expect("no wgpu adapter");
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut resources = RenderResources::new(&device, format);
    let target = new_target(&device, format, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let sweep = synthetic_sweep();
    let table = crate::colormap::default_table(Moment::Reflectivity);
    let camera = Camera::at_lonlat(-97.0, 35.0, 7.0);
    let warning = |color| std::sync::Arc::new(OverlayUpload {
        vertices: [(-0.001, -0.001), (0.001, -0.001), (0.001, 0.001), (-0.001, 0.001)]
            .into_iter().map(|(x, y)| OverlayVertex::new([camera.center.0 + x, camera.center.1 + y], color, [0., 0., OverlayVertex::ALERT_FILL])).collect(),
        indices: vec![0, 1, 2, 0, 2, 3],
    });
    let mut live = performance_callback(&sweep, table, camera, false);
    live.draw_radar = false;
    live.radar_upload = None;
    live.warning_overlay = Some(warning([1.0, 0.0, 0.0, 1.0]));
    let mut archive = performance_callback(&sweep, table, camera, false);
    archive.pane = 1;
    archive.draw_radar = false;
    archive.radar_upload = None;
    archive.warning_overlay = Some(warning([0.0, 1.0, 0.0, 1.0]));
    resources.prepare_pane(&device, &queue, &live);
    resources.prepare_pane(&device, &queue, &archive);
    let center_pixel = |resources: &RenderResources, pane| {
        resources.draw_pane(&device, &queue, &view, pane, wgpu::Color::BLACK);
        let pixels = read_target(&device, &queue, &target, GOLDEN_SIZE);
        let center = (GOLDEN_SIZE as usize / 2) * (GOLDEN_SIZE as usize + 1) * 4;
        <[u8; 4]>::try_from(&pixels[center..center + 4]).unwrap()
    };
    assert_eq!(center_pixel(&resources, 0), [255, 0, 0, 255]);
    assert_eq!(center_pixel(&resources, 1), [0, 255, 0, 255]);
    // Zoom and the slider share a uniform. The other pane and both meshes stay intact.
    let opacity = |zoom| crate::field_atlas::alert_fill_opacity(100, zoom, crate::settings::AlertStyle::DEFAULT_FADE_ZOOM);
    archive.alert_opacity = opacity(6.85);
    resources.prepare_pane(&device, &queue, &archive);
    let [red, green, blue, alpha] = center_pixel(&resources, 1);
    assert_eq!([red, blue, alpha], [0, 0, 255]);
    // Half-intensity linear green encoded to sRGB, allowing for GPU rounding.
    assert!((187..=189).contains(&green), "half fill rendered as {green}");
    archive.alert_opacity = opacity(7.35);
    resources.prepare_pane(&device, &queue, &archive);
    assert_eq!(center_pixel(&resources, 1), [0, 0, 0, 255]);
    assert_eq!(center_pixel(&resources, 0), [255, 0, 0, 255]);
    archive.alert_opacity = opacity(6.35);
    resources.prepare_pane(&device, &queue, &archive);
    assert_eq!(center_pixel(&resources, 1), [0, 255, 0, 255]);
    archive.warning_overlay = None;
    resources.prepare_pane(&device, &queue, &archive);
    assert_eq!(center_pixel(&resources, 1), [0, 0, 0, 255]);
    assert_eq!(center_pixel(&resources, 0), [255, 0, 0, 255]);

    // Center on a return in the synthetic sweep's eastern wedge. A close-up
    // warning must leave the underlying radar color unchanged.
    let close = Camera::at_lonlat(-96.66, 35.0, 7.357643);
    let mut radar = performance_callback(&sweep, table, close, false);
    radar.alert_opacity = opacity(close.zoom);
    resources.prepare_pane(&device, &queue, &radar);
    let echo = center_pixel(&resources, 0);
    assert_ne!(echo, [0, 0, 0, 255]);
    radar.radar_upload = None;
    radar.warning_overlay = Some(warning([1.0, 0.0, 0.0, 1.0]));
    resources.prepare_pane(&device, &queue, &radar);
    assert_eq!(center_pixel(&resources, 0), echo);
    radar.alert_opacity = 1.0;
    resources.prepare_pane(&device, &queue, &radar);
    assert_eq!(center_pixel(&resources, 0), [255, 0, 0, 255]);
}
#[test]
#[ignore = "gpu"]
fn gpu_radar_value_surface_is_raised_cached_and_pane_local() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let (device, queue, _) = init_gpu(&rt).unwrap();
    let target = new_target(&device, wgpu::TextureFormat::Rgba8UnormSrgb, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let sweep = synthetic_sweep();
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let mut camera = Camera::at_lonlat(-97.0, 35.0, 7.0);
    camera.set_orientation(45.0, 25.0);
    let mut cb = performance_callback(&sweep, &table, camera, false);
    let mut resources = RenderResources::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb);
    let render = |resources: &mut RenderResources, cb: &MapCallback| {
        resources.render_once(&device, &queue, &view, cb, wgpu::Color::TRANSPARENT);
        read_target(&device, &queue, &target, GOLDEN_SIZE)
    };
    let flat = render(&mut resources, &cb);
    cb.radar_surface = true;
    let raised = render(&mut resources, &cb);
    let changes = flat.as_chunks::<4>().0.iter().zip(raised.as_chunks::<4>().0.iter()).filter(|(a,b)| a != b).count();
    assert!(changes > 200, "value surface must displace visible radar: {changes}");
    assert!(raised.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count() > 100);
    cb.radar_upload = None;
    assert_eq!(raised, render(&mut resources, &cb), "unchanged frames reuse the depth-resolved image");
    cb.radar_relief = 0.5;
    let lower = render(&mut resources, &cb);
    assert!(lower != raised && lower != flat, "adjusting relief must redraw a paused scan");
    cb.radar_relief = 0.0;
    assert_eq!(flat, render(&mut resources, &cb), "zero relief must render the original tilted sweep");
    cb.radar_relief = 1.0;
    let mut other = performance_callback(&sweep, &table, camera, false);
    other.pane = 1;
    assert_eq!(flat, render(&mut resources, &other), "a second pane retains its flat mode");
    assert_eq!(raised, render(&mut resources, &cb), "second pane must not overwrite the surface");
    cb.radar_surface = false;
    assert_eq!(flat, render(&mut resources, &cb), "2D restoration is exact with retained data");
    if let Ok(dir) = std::env::var("HOOKECHO_SURFACE_TEST_OUTPUT") {
        std::fs::create_dir_all(&dir).unwrap();
        for (name, pixels) in [("flat", &flat), ("surface", &raised)] {
            image::save_buffer(std::path::Path::new(&dir).join(format!("{name}.png")), pixels, GOLDEN_SIZE, GOLDEN_SIZE, image::ColorType::Rgba8).unwrap();
        }
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_radar_value_surface_precision_height_and_alpha_agree() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let (device, queue, _) = init_gpu(&rt).unwrap();
    let target = new_target(&device, wgpu::TextureFormat::Rgba8UnormSrgb, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let mut camera = Camera::at_lonlat(-97.0, 35.0, 7.0);
    camera.set_orientation(45.0, 0.0);
    let mut resources = RenderResources::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb);
    let mut centroids = Vec::new();
    for (raw, precision) in [(128u8, false), (128, true), (255, false)] {
        let mut sweep = synthetic_sweep();
        sweep.data.fill(0);
        for az in 40..80 { for gate in 40..80 { sweep.data[az * sweep.gate_count + gate] = raw; } }
        if precision { sweep.data16 = Some(sweep.data.iter().map(|&r| if r < 2 {u16::from(r)} else { (2.0 + (f32::from(r) - 2.0) / 253.0 * 65533.0).round() as u16 }).collect()); }
        let mut cb = performance_callback(&sweep, &table, camera, false);
        cb.radar_surface = true;
        for rgba in cb.radar_upload.as_mut().unwrap().lut.as_chunks_mut::<4>().0 { rgba.copy_from_slice(&[255,255,255,128]); }
        resources.render_once(&device, &queue, &view, &cb, wgpu::Color::TRANSPARENT);
        let image = read_target(&device, &queue, &target, GOLDEN_SIZE);
        let pixels: Vec<_> = image.as_chunks::<4>().0.iter().enumerate().filter(|(_,p)| p[3] > 100).collect();
        assert!(pixels.len() > 8, "valid patch missing");
        assert!(pixels.iter().all(|(_,p)| (126..=129).contains(&p[3])), "opacity was squared or compounded");
        centroids.push(pixels.iter().map(|(i,_)| (i / GOLDEN_SIZE as usize) as f32).sum::<f32>() / pixels.len() as f32);
    }
    assert!((centroids[0] - centroids[1]).abs() < 0.5, "R8/R16 normalized heights disagree: {centroids:?}");
    assert!(centroids[2] + 12.0 < centroids[0], "stronger values must rise farther: {centroids:?}");
}

#[test]
#[ignore = "gpu"]
fn gpu_radar_value_surface_preserves_isolated_returns_at_close_zoom() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let (device, queue, _) = init_gpu(&rt).unwrap();
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let target = new_target(&device, format, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let table = crate::colormap::default_table(Moment::Reflectivity);
    let mut resources = RenderResources::new(&device, format);
    // With mesh strides of 3 gates and 2 radials, each echo falls entirely
    // between the sampled vertices. The folded radial must remain clear.
    let mut sweep = synthetic_sweep();
    sweep.az_bins = 720;
    sweep.gate_count = 769;
    sweep.data = vec![0; sweep.az_bins * sweep.gate_count];
    for (az, raw) in [(1, 180), (2, 1), (3, 180)] {
        sweep.data[az * sweep.gate_count + 49] = raw;
    }
    let center_alpha = |resources: &mut RenderResources, sweep: &BinnedSweep, bearing, smooth| {
        let [lon, lat] = crate::geo::destination_point([-97., 35.], bearing, 14.5);
        let mut camera = Camera::at_lonlat(lon, lat, 12.);
        camera.set_orientation(45., 25.);
        let mut cb = performance_callback(sweep, table, camera, smooth);
        cb.radar_surface = true;
        cb.radar_relief = 2.;
        resources.render_once(&device, &queue, &view, &cb, wgpu::Color::TRANSPARENT);
        let image = read_target(&device, &queue, &target, GOLDEN_SIZE);
        let center = (GOLDEN_SIZE as usize / 2) * (GOLDEN_SIZE as usize + 1);
        image[center * 4 + 3]
    };
    for smooth in [false, true] {
        assert!(center_alpha(&mut resources, &sweep, 0.75, smooth) > 0);
        assert_eq!(center_alpha(&mut resources, &sweep, 1.25, smooth), 0);
        assert!(center_alpha(&mut resources, &sweep, 1.75, smooth) > 0);
    }
    // At z12 an unbounded peak is taller than the camera. A solid sweep
    // must still cover the center of a small pane at maximum relief.
    sweep.data.fill(250);
    assert!(center_alpha(&mut resources, &sweep, 0.75, false) > 0);
}

#[test]
#[ignore = "gpu"]
fn gpu_radar_value_surface_clips_missing_folded_and_filtered_gates() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let (device, queue, _) = init_gpu(&rt).unwrap();
    let target = new_target(&device, wgpu::TextureFormat::Rgba8UnormSrgb, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let mut camera = Camera::at_lonlat(-97.0, 35.0, 7.0);
    camera.set_orientation(45.0, 0.0);
    let mut resources = RenderResources::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb);
    for (raw, precision, transparent) in [(0, false, false), (1, false, false), (0, true, false), (1, true, false), (200, false, true), (200, true, true)] {
        let mut sweep = synthetic_sweep();
        sweep.data.fill(raw);
        if precision { sweep.data16 = Some(vec![u16::from(raw); sweep.data.len()]); }
        let mut cb = performance_callback(&sweep, &table, camera, false);
        cb.radar_surface = true;
        if transparent { for rgba in cb.radar_upload.as_mut().unwrap().lut.as_chunks_mut::<4>().0 { rgba[3] = 0; } }
        resources.render_once(&device, &queue, &view, &cb, wgpu::Color::TRANSPARENT);
        let image = read_target(&device, &queue, &target, GOLDEN_SIZE);
        assert!(image.as_chunks::<4>().0.iter().all(|p| p[3] == 0), "reserved/filtered data created geometry: raw={raw} precision={precision}");
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_satellite_frames_with_the_same_tile_id_remain_independent() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let (device, queue, _) = init_gpu(&rt).unwrap();
    let target = new_target(&device, wgpu::TextureFormat::Rgba8UnormSrgb, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let sweep = synthetic_sweep();
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let camera = Camera::at_lonlat(0.0, 0.0, 0.0);
    let mut callback = performance_callback(&sweep, &table, camera, false);
    callback.draw_radar = false;
    callback.radar_upload = None;
    callback.visible = vec![crate::render::VisibleTile { id: (0, 0, 0), world_min: [0.0; 2], world_max: [1.0; 2] }];
    let mut resources = RenderResources::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb);
    let mut first = None;
    for (key, color) in [(0x1001, [255, 0, 0, 255]), (0x2001, [0, 0, 255, 255]), (0x1001, [255, 0, 0, 255])] {
        callback.basemap_key = key;
        callback.new_tiles = if first.is_some() && key == 0x1001 { Vec::new() } else { vec![crate::render::PendingTile { id: (0, 0, 0), style: key, rgba: color.repeat(4), width: 2, height: 2 }] };
        resources.render_once(&device, &queue, &view, &callback, clear_color());
        let pixels = read_target(&device, &queue, &target, GOLDEN_SIZE);
        let center = ((GOLDEN_SIZE / 2 * GOLDEN_SIZE + GOLDEN_SIZE / 2) * 4) as usize;
        assert_eq!(&pixels[center..center + 4], &color);
        if let Some(first) = &first { if key == 0x1001 { assert_eq!(&pixels, first); } } else { first = Some(pixels); }
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_closest_zoom_pans_preserve_geographic_position() {
    use crate::render::{OverlayUpload, OverlayVertex};
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (device, queue, _) = init_gpu(&rt).unwrap();
    let target = new_target(&device, wgpu::TextureFormat::Rgba8UnormSrgb, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let sweep = synthetic_sweep();
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let vp = (GOLDEN_SIZE as f32, GOLDEN_SIZE as f32);
    let mut resources = RenderResources::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb);
    for zoom in [18.0, 19.0, 20.0] {
        for (lon, lat) in [(-97.303, 32.573), (139.75, 35.68)] {
            for projection in 0..3 {
                let mut camera = Camera::at_lonlat(lon, lat, zoom);
                camera.globe = projection == 2;
                if projection == 1 { camera.set_orientation(40.0, 25.0); }
                let anchor = camera.center;
                let wpp = camera.world_per_pixel();
                for step in 0..12 {
                    camera.center = (anchor.0 + step as f64 * wpp, anchor.1 + step as f64 * wpp);
                    let mut cb = performance_callback(&sweep, &table, camera, false);
                    cb.radar_upload = None; cb.draw_radar = false; cb.draw_overlay = true;
                    if step == 0 {
                        cb.overlay_upload = Some(OverlayUpload {
                            vertices: [(-4.0,-4.0),(4.0,-4.0),(4.0,4.0),(-4.0,4.0)].map(|(x,y)|
                                OverlayVertex::new([anchor.0 + x*wpp, anchor.1 + y*wpp], [1.0;4], [0.0;3])).to_vec(),
                            indices: vec![0,1,2,0,2,3],
                        });
                    }
                    resources.render_once(&device, &queue, &view, &cb, wgpu::Color::BLACK);
                    let pixels = read_target(&device, &queue, &target, GOLDEN_SIZE);
                    let (mut sx, mut sy, mut count) = (0.0, 0.0, 0.0);
                    for (i, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
                        if pixel[0] > 180 {
                            sx += (i % GOLDEN_SIZE as usize) as f64 + 0.5;
                            sy += (i / GOLDEN_SIZE as usize) as f64 + 0.5;
                            count += 1.0;
                        }
                    }
                    assert!(count > 0.0, "mark disappeared at zoom {zoom}, projection {projection}");
                    let expected = camera.world_to_screen(anchor, vp);
                    assert!((sx/count - expected.0 as f64).abs() < 0.65 && (sy/count - expected.1 as f64).abs() < 0.65,
                        "zoom {zoom} lon {lon} projection {projection} step {step}: GPU {:?}, CPU {expected:?}", (sx/count,sy/count));
                }
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_street_zoom_raster_and_weather_edges_follow_picking() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (device, queue, _) = init_gpu(&rt).unwrap();
    let target = new_target(&device, wgpu::TextureFormat::Rgba8UnormSrgb, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let mut resources = RenderResources::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb);
    let mut sweep = synthetic_sweep();
    sweep.radar_lon = 139.75; sweep.radar_lat = 35.68;
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let vp = (GOLDEN_SIZE as f32, GOLDEN_SIZE as f32);
    for zoom in [18.0, 19.0, 20.0] {
        for projection in 0..3 {
            let globe = projection == 2;
            let mut camera = Camera::at_lonlat(sweep.radar_lon as f64, sweep.radar_lat as f64, zoom);
            camera.globe = globe;
            if projection == 1 { camera.set_orientation(40.0, 25.0); }
            let anchor = camera.center;
            for step in 0..12 {
                camera.center.0 = anchor.0 + step as f64 * camera.world_per_pixel();
                let mut cb = performance_callback(&sweep, &table, camera, false);
                let up = cb.radar_upload.as_mut().unwrap();
                up.uniform[2] = -0.125;
                up.uniform[6] = 0.0;
                for (row, gates) in up.data.chunks_mut(sweep.gate_count).enumerate() {
                    gates.fill(if row < sweep.az_bins / 2 { 128 } else { 0 });
                }
                up.lut = [255u8; 4].repeat(256*3);
                for row in 0..3 { up.lut[row*1024..row*1024+4].fill(0); }
                resources.render_once(&device, &queue, &view, &cb, wgpu::Color::BLACK);
                let radar = read_target(&device, &queue, &target, GOLDEN_SIZE);
                cb.radar_upload = None; cb.draw_radar = false;
                cb.field_uploads = vec![(crate::render::FieldLayer::Mrms, crate::render::MrmsUpload {
                    data: vec![0,0,0,255, 255,255,255,255].into(), rgba: true, nx: 2, ny: 1,
                    world_min: [0.0; 2], world_max: [1.0; 2],
                    uniform: [139.25,36.68,140.25,34.68,2.0,1.0,1.0,1.0,0.0,0.0,0.0,0.0], lut: vec![0; 1024],
                })];
                cb.field_draws = vec![(crate::render::FieldLayer::Mrms,1.0)];
                resources.render_once(&device, &queue, &view, &cb, wgpu::Color::BLACK);
                let field = read_target(&device, &queue, &target, GOLDEN_SIZE);
                cb.field_draws.clear(); cb.field_uploads.clear();
                cb.visible = crate::tiles::tile_cover(&camera, vp, zoom as u8, 0.0);
                cb.new_tiles = cb.visible.iter().map(|tile| crate::render::PendingTile {
                    id: tile.id, style: 0, width: 256, height: 1,
                    rgba: (0..256).flat_map(|x| {
                        let wx = (tile.id.1 as f64 + (x as f64 + 0.5)/256.0) / 2f64.powf(zoom);
                        if wx >= anchor.0 { [255; 4] } else { [0,0,0,255] }
                    }).collect(),
                }).collect();
                resources.render_once(&device, &queue, &view, &cb, wgpu::Color::BLACK);
                let raster = read_target(&device, &queue, &target, GOLDEN_SIZE);
                for y in [60, 140] { for x in 60..140 {
                    let world = camera.pick_world((x as f32 + 0.5, y as f32 + 0.5), vp).unwrap();
                    let delta_px = (world.0-anchor.0)/camera.world_per_pixel();
                    if delta_px.abs() < 1.1 { continue; }
                    let at = ((y*GOLDEN_SIZE+x)*4) as usize;
                    for (name, pixels) in [("radar", &radar), ("field", &field), ("raster", &raster)] {
                        assert_eq!(pixels[at] > 128, delta_px > 0.0,
                            "{name} zoom {zoom}, globe {globe}, pan {step}, pixel {x},{y}, offset {delta_px}");
                    }
                } }
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_field_world_wrap_and_poles_match_cpu_picking() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (device, queue, _) = init_gpu(&rt).unwrap();
    let target = new_target(&device, wgpu::TextureFormat::Rgba8UnormSrgb, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let mut resources = RenderResources::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb);
    let sweep = synthetic_sweep();
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let vp = (GOLDEN_SIZE as f32, GOLDEN_SIZE as f32);
    let palette = [[255,0,0,255], [0,255,0,255], [0,0,255,255], [255,255,0,255],
        [255,0,255,255], [0,255,255,255], [255,255,255,255], [0,0,0,255]];
    for (lon, lat, globe, bounds) in [
        (150.0, 20.0, true, [-130.0, 60.0, -60.0, 10.0]),
        (150.0, 0.0, true, [-180.0, 85.0, 180.0, -85.0]),
        (-150.0, 0.0, true, [-180.0, 90.0, 180.0, -90.0]),
        (0.0, 0.0, false, [-180.0, 90.0, 180.0, -90.0]),
        (0.0, 70.0, false, [-180.0, 90.0, 180.0, -90.0]),
    ] {
        let mut camera = Camera::at_lonlat(lon, lat, if globe { 1.0 } else { 2.0 });
        camera.globe = globe;
        let mut cb = performance_callback(&sweep, &table, camera, false);
        cb.draw_radar = false; cb.radar_upload = None;
        cb.field_uploads = vec![(crate::render::FieldLayer::Mrms, crate::render::MrmsUpload {
            data: palette.concat().into(), rgba: true, nx: 2, ny: 4,
            world_min: [0.0; 2], world_max: [1.0; 2],
            uniform: [bounds[0],bounds[1],bounds[2],bounds[3],2.0,4.0,1.0,1.0,0.0,0.0,0.0,0.0],
            lut: vec![0; 1024],
        })];
        cb.field_draws = vec![(crate::render::FieldLayer::Mrms, 1.0)];
        resources.render_once(&device, &queue, &view, &cb, wgpu::Color::TRANSPARENT);
        let pixels = read_target(&device, &queue, &target, GOLDEN_SIZE);
        let mut checked = 0;
        for y in (3..GOLDEN_SIZE-3).step_by(3) { for x in (3..GOLDEN_SIZE-3).step_by(3) {
            let pixel = &pixels[((y*GOLDEN_SIZE+x)*4) as usize..][..4];
            let Some(world) = camera.pick_world((x as f32+0.5,y as f32+0.5),vp) else {
                assert_eq!(pixel[3], 0, "field must not color sky"); continue;
            };
            let (point_lon, point_lat) = crate::render::mercator::world_to_lonlat(world.0.rem_euclid(1.0),world.1);
            let u = (point_lon-bounds[0] as f64)/(bounds[2]-bounds[0]) as f64;
            let v = (bounds[1] as f64-point_lat)/(bounds[1]-bounds[3]) as f64;
            // Exclude exact grid edges; the independent CPU projection picks the texel.
            if (u*2.0-(u*2.0).round()).abs()<0.002 || (v*4.0-(v*4.0).round()).abs()<0.002 { continue; }
            if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                let index = (v*4.0) as usize*2+(u*2.0) as usize;
                assert_eq!(pixel,palette[index],"field {bounds:?}, camera {lon},{lat}, globe {globe}, pixel {x},{y}, picked {point_lon},{point_lat}");
                checked += 1;
            } else { assert_eq!(pixel[3],0,"field must respect geographic bounds"); }
        } }
        assert!(checked > 20,"fixture must include visible source pixels: {checked}");
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_polar_raster_world_copies_preserve_texture_coordinates() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (device, queue, _) = init_gpu(&rt).unwrap();
    let target = new_target(&device, wgpu::TextureFormat::Rgba8UnormSrgb, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let mut resources = RenderResources::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb);
    let sweep = synthetic_sweep();
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let vp = (GOLDEN_SIZE as f32, GOLDEN_SIZE as f32);
    let palette = [[255,0,0,255], [0,255,0,255], [0,0,255,255], [255,255,0,255]];
    let mut camera = Camera::at_lonlat(45.0,80.0,0.0);
    camera.globe = true;
    let mut cb = performance_callback(&sweep, &table, camera, false);
    cb.draw_radar = false; cb.radar_upload = None;
    cb.visible = crate::tiles::tile_cover(&camera,vp,2,0.0);
    cb.new_tiles = cb.visible.iter().map(|tile| crate::render::PendingTile {
        id: tile.id, style: 0, width: 64, height: 1,
        rgba: (0..64).flat_map(|x| palette[x/16]).collect(),
    }).collect();
    resources.render_once(&device,&queue,&view,&cb,wgpu::Color::TRANSPARENT);
    let pixels = read_target(&device,&queue,&target,GOLDEN_SIZE);
    let mut checked = 0;
    for y in (4..GOLDEN_SIZE-4).step_by(7) { for x in (4..GOLDEN_SIZE-4).step_by(9) {
        let Some(world) = camera.pick_world((x as f32+0.5,y as f32+0.5),vp) else {continue;};
        let uv = (world.0*4.0).rem_euclid(1.0);
        // Stay clear of bilinear color transitions and the Mercator latitude limit.
        if (uv*4.0-(uv*4.0).round()).abs()<0.15 || !(0.01..0.99).contains(&world.1) {continue;}
        let pixel = &pixels[((y*GOLDEN_SIZE+x)*4) as usize..][..4];
        assert_eq!(pixel,palette[(uv*4.0) as usize],"polar texture at {x},{y}, world {world:?}, uv {uv}");
        checked += 1;
    } }
    assert!(checked > 100);
}

#[test]
#[ignore = "gpu"]
fn gpu_vector_world_copies_match_cpu_projection_across_antimeridian() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let (device, queue, _) = init_gpu(&rt).unwrap();
    let target = new_target(&device, wgpu::TextureFormat::Rgba8UnormSrgb, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let sweep = synthetic_sweep();
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let vp = (GOLDEN_SIZE as f32, GOLDEN_SIZE as f32);
    let mut resources = RenderResources::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb);
    for (center_lon, feature_lon) in [(179.0, -179.0), (-179.0, 179.0)] {
        for pitch in [0.0, 55.0] {
            let mut camera = Camera::at_lonlat(center_lon, 0.0, 5.0);
            camera.pitch_deg = pitch;
            camera.bearing_deg = if pitch == 0.0 { 0.0 } else { 30.0 };
            let mut callback = performance_callback(&sweep, &table, camera, false);
            callback.draw_radar = false;
            callback.radar_upload = None;
            callback.clear_vector = true;
            callback.planar = camera.planar_uniform(vp);
            callback.visible_vector = crate::tiles::tile_cover(&camera, vp, 5, 0.0);
            let world = crate::render::mercator::lonlat_to_world(feature_lon, 1.0);
            let id = (5, (world.0 * 32.0).floor() as u32, (world.1 * 32.0).floor() as u32);
            let tile = callback.visible_vector.iter().find(|tile| tile.id == id).unwrap();
            let screen = camera.world_to_screen((world.0 + tile.world_copy() as f64, world.1), vp);
            let vertices = [[-0.001, -0.001], [0.001, -0.001], [0.001, 0.001], [-0.001, 0.001]]
                .map(|offset| crate::render::OverlayVertex { world_low: [0.0; 2],
                    world: [world.0 as f32 + offset[0], world.1 as f32 + offset[1]],
                    color: [1.0, 0.0, 0.0, 1.0], offset: [0.0; 3],
                }).to_vec();
            callback.new_vector_tiles = vec![crate::render::PendingVectorTile {
                id, vertices, indices: vec![0, 1, 2, 0, 2, 3],
                foreground_vertices: vec![], foreground_indices: vec![],
            }];
            resources.render_once(&device, &queue, &view, &callback, clear_color());
            let pixels = read_target(&device, &queue, &target, GOLDEN_SIZE);
            let pixel = ((screen.1.round() as u32 * GOLDEN_SIZE + screen.0.round() as u32) * 4) as usize;
            assert_eq!(&pixels[pixel..pixel + 4], &[255, 0, 0, 255], "lon {center_lon}, pitch {pitch}, screen {screen:?}");
        }
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_vector_styles_with_the_same_tile_id_remain_pane_local() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let (device, queue, _) = init_gpu(&rt).unwrap();
    let target = new_target(&device, wgpu::TextureFormat::Rgba8UnormSrgb, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let sweep = synthetic_sweep();
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let mut callback = performance_callback(&sweep, &table, Camera::at_lonlat(0.0, 0.0, 0.0), false);
    callback.draw_radar = false;
    callback.radar_upload = None;
    callback.visible_vector = vec![crate::render::VisibleTile { id: (0, 0, 0), world_min: [0.0; 2], world_max: [1.0; 2] }];
    let mut resources = RenderResources::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb);
    let center = ((GOLDEN_SIZE / 2 * GOLDEN_SIZE + GOLDEN_SIZE / 2) * 4) as usize;
    for (pane, color, upload, clear) in [
        (0, [255, 0, 0, 255], true, false),
        (1, [0, 0, 255, 255], true, false),
        (0, [0, 255, 0, 255], true, true),
        (1, [0, 0, 255, 255], false, false),
    ] {
        callback.pane = pane;
        callback.clear_vector = clear;
        callback.new_vector_tiles = if upload {
            let rgba = color.map(|v| v as f32 / 255.0);
            vec![crate::render::PendingVectorTile {
                id: (0, 0, 0),
                vertices: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|world| crate::render::OverlayVertex { world_low: [0.0; 2], world, color: rgba, offset: [0.0; 3] }).to_vec(),
                indices: vec![0, 1, 2, 0, 2, 3], foreground_vertices: vec![], foreground_indices: vec![],
            }]
        } else { vec![] };
        resources.render_once(&device, &queue, &view, &callback, clear_color());
        let pixels = read_target(&device, &queue, &target, GOLDEN_SIZE);
        assert_eq!(&pixels[center..center + 4], &color);
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_abi_fields_remain_independent_between_panes() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let (device, queue, _) = init_gpu(&rt).unwrap();
    let target = new_target(&device, wgpu::TextureFormat::Rgba8UnormSrgb, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let sweep = synthetic_sweep();
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let mut cb = performance_callback(&sweep, &table, Camera::at_lonlat(0.0, 0.0, 0.0), false);
    cb.draw_radar = false; cb.radar_upload = None;
    let layer = crate::render::FieldLayer::GoesTrueColor;
    cb.field_draws = vec![(layer, 1.0)];
    let mut resources = RenderResources::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb);
    let center = ((GOLDEN_SIZE / 2 * GOLDEN_SIZE + GOLDEN_SIZE / 2) * 4) as usize;
    for (pane, color, upload, drop) in [
        (0, [255, 0, 0, 255], true, false), (1, [0, 0, 255, 255], true, false),
        (0, [255, 255, 0, 255], true, false), (1, [0, 0, 255, 255], false, false),
        (0, [0, 255, 0, 255], true, true), (1, [0, 0, 255, 255], false, false),
    ] {
        cb.pane = pane;
        cb.drop_fields = if drop { vec![layer] } else { vec![] };
        cb.field_uploads = if upload { vec![(layer, crate::render::MrmsUpload {
            data: color.repeat(4).into(), rgba: true, nx: 2, ny: 2,
            world_min: [0.0; 2], world_max: [1.0; 2],
            uniform: [-180.0,85.0,180.0,-85.0,2.0,2.0,1.0,1.0,0.0,0.0,0.0,0.0], lut: vec![0; 1024],
        })] } else { vec![] };
        resources.render_once(&device, &queue, &view, &cb, clear_color());
        let pixels = read_target(&device, &queue, &target, GOLDEN_SIZE);
        assert_eq!(&pixels[center..center + 4], &color);
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_upload_acknowledges_prepared_data_and_requires_full_reupload_after_eviction() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let (device, queue, _) = init_gpu(&rt).unwrap();
    let mut resources = RenderResources::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb);
    let sweep = synthetic_sweep();
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let camera = Camera::at_lonlat(0.0, 0.0, 0.0);
    let mut callback = performance_callback(&sweep, &table, camera, false);
    callback.pane = 1;
    callback.live_pane_count = Some(2);
    callback.radar_upload.as_mut().unwrap().upload_token = 42;
    assert_eq!(resources.upload_tokens()[1], 0, "queued data is not acknowledged");
    resources.prepare_pane(&device, &queue, &callback);
    assert_eq!(resources.upload_tokens()[1], 42);
    callback.pane = 0;
    callback.live_pane_count = Some(1);
    callback.radar_upload = None;
    resources.prepare_pane(&device, &queue, &callback);
    assert_eq!(resources.upload_tokens()[1], 0, "closed pane loses its acknowledgement");
    callback.pane = 1;
    callback.live_pane_count = Some(2);
    callback.radar_upload = Some(crate::app::to_upload(&sweep, &table, None, false, None, None, true));
    callback.radar_upload.as_mut().unwrap().upload_token = 43;
    resources.prepare_pane(&device, &queue, &callback);
    assert_eq!(resources.upload_tokens()[1], 0, "LUT-only update cannot restore an evicted texture");
    callback.radar_upload = Some(crate::app::to_upload(&sweep, &table, None, false, None, None, false));
    callback.radar_upload.as_mut().unwrap().upload_token = 43;
    resources.prepare_pane(&device, &queue, &callback);
    assert_eq!(resources.upload_tokens()[1], 43);
}

#[test]
#[ignore = "gpu"]
fn gpu_closed_panes_release_allocations_and_reopen_without_growth() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let (device, queue, _) = init_gpu(&rt).unwrap();
    let mut resources = RenderResources::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb);
    let sweep = synthetic_sweep();
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let camera = Camera::at_lonlat(0.0, 0.0, 0.0);
    let mut full = None;
    for _ in 0..8 {
        for pane in 0..4 {
            let mut callback = performance_callback(&sweep, &table, camera, false);
            callback.pane = pane;
            callback.live_pane_count = Some(4);
            callback.new_vector_tiles = vec![crate::render::PendingVectorTile {
                id: (0,0,0), vertices: [[0.0,0.0],[1.0,0.0],[0.0,1.0]].map(|world| crate::render::OverlayVertex { world_low: [0.0; 2], world, color: [1.0;4], offset:[0.0;3] }).to_vec(),
                indices: vec![0,1,2], foreground_vertices: vec![], foreground_indices: vec![],
            }];
            resources.prepare_pane(&device, &queue, &callback);
        }
        let bytes = resources.memory_bytes();
        if let Some(full) = full { assert_eq!(bytes, full, "repeated reopen must not grow resources"); }
        else { full = Some(bytes); }
        let mut callback = performance_callback(&sweep, &table, camera, false);
        callback.live_pane_count = Some(2);
        callback.radar_upload = None;
        resources.prepare_pane(&device, &queue, &callback);
        let reduced = resources.memory_bytes();
        assert!(reduced.0 < bytes.0, "closed radar and vector GPU allocations must be freed");
        assert!(reduced.1 < bytes.1, "closed CPU upload shadows must be freed");
    }
}

#[test]
#[ignore = "gpu benchmark"]
fn gpu_performance_matrix() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let (device, queue, adapter) = init_gpu(&rt).expect("no GPU adapter");
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let target = new_target(&device, format, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let mut rows = Vec::new();
    for globe in [false, true] {
        for precision in [false, true] {
            for smooth in [false, true] {
                for panes in [1_u32, 2, 4] {
                    for partial in [false, true] {
                        let mut sweep = synthetic_sweep();
                        if precision {
                            sweep.data16 = Some(
                                sweep
                                    .data
                                    .iter()
                                    .map(|value| match value {
                                        0 => 0,
                                        1 => 1,
                                        value => {
                                            2 + ((*value as u32 - 2) * 65_533 / 253) as u16
                                        }
                                    })
                                    .collect(),
                            );
                        }
                        let mut camera = Camera::at_lonlat(-97.0, 35.0, 8.5);
                        camera.globe = globe;
                        let mut resources = RenderResources::new(&device, format);
                        let mut enqueue = Vec::new();
                        let mut completed = Vec::new();
                        let mut peak = 0;
                        let mut reference_pixels = None;
                        for iteration in 0..15 {
                            if iteration > 0 {
                                let changed = if partial {
                                    sweep.gate_count
                                } else {
                                    sweep.data.len()
                                };
                                for value in &mut sweep.data[..changed] {
                                    if *value > 1 {
                                        *value = if *value == 255 { 2 } else { *value + 1 };
                                    }
                                }
                                if let Some(data) = &mut sweep.data16 {
                                    for value in &mut data[..changed] {
                                        if *value > 1 {
                                            *value =
                                                if *value > 65_000 { 2 } else { *value + 257 };
                                        }
                                    }
                                }
                            }
                            let start = std::time::Instant::now();
                            for pane in 0..panes {
                                let mut callback =
                                    performance_callback(&sweep, &table, camera, smooth);
                                callback.pane = pane;
                                callback.radar_upload.as_mut().unwrap().uniform[19] =
                                    f32::from(smooth);
                                resources.render_once(
                                    &device,
                                    &queue,
                                    &view,
                                    &callback,
                                    clear_color(),
                                );
                            }
                            let submitted = start.elapsed().as_secs_f64() * 1000.0;
                            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                            let elapsed = start.elapsed().as_secs_f64() * 1000.0;
                            peak = peak.max(resources.memory_bytes().0);
                            if iteration >= 5 {
                                enqueue.push(submitted);
                                completed.push(elapsed);
                            }
                            if iteration == 5 {
                                crate::gpu_metrics::reset_samples();
                            }
                            if iteration == 14 {
                                reference_pixels =
                                    Some(read_target(&device, &queue, &target, GOLDEN_SIZE));
                            }
                        }
                        // Resolve the last measured draw; the additional draw itself is not sampled.
                        resources.draw_pane(&device, &queue, &view, panes - 1, clear_color());
                        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                        // Incremental and fresh uploads must yield the same final image for every mode.
                        let mut fresh = RenderResources::new(&device, format);
                        let mut callback = performance_callback(&sweep, &table, camera, smooth);
                        callback.radar_upload.as_mut().unwrap().uniform[19] = f32::from(smooth);
                        fresh.render_once(&device, &queue, &view, &callback, clear_color());
                        assert_eq!(
                            reference_pixels.unwrap(),
                            read_target(&device, &queue, &target, GOLDEN_SIZE)
                        );
                        let summarize = |mut values: Vec<f64>| {
                            values.sort_by(f64::total_cmp);
                            serde_json::json!({"p50_ms":values[(values.len()-1)/2], "p95_ms":values[((values.len()-1)*95).div_ceil(100)]})
                        };
                        rows.push(serde_json::json!({"globe":globe,"precision":precision,"smoothing":smooth,"panes":panes,"update":if partial {"one_row"} else {"full_sweep"},"enqueue":summarize(enqueue),"synchronized_frame":summarize(completed),"last_pane_map_gpu_p50_p95_ms":crate::gpu_metrics::percentiles(panes-1),"peak_nominal_gpu_bytes":peak,"image_equal":true}));
                    }
                }
            }
        }
    }
    let info = adapter.get_info();
    let report = serde_json::json!({"schema":"hookecho.performance-matrix/v1","fixture":"synthetic 90-degree wedge and range rings","build":"native test profile","adapter":info.name,"backend":format!("{:?}",info.backend),"driver":info.driver,"viewport":[GOLDEN_SIZE,GOLDEN_SIZE],"warmup_frames":5,"sample_frames":10,"limits":"Includes synchronous readback polling for completed-frame timings; no network, map tiles or live latency. GPU samples cover map draws only.","rows":rows});
    if let Ok(path) = std::env::var("HOOKECHO_PERFORMANCE_REPORT") {
        std::fs::write(path, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
    }
    println!(
        "performance matrix: {} verified cases on {}",
        report["rows"].as_array().unwrap().len(),
        info.name
    );
}

#[test]
#[ignore = "gpu"]
fn gpu_dirty_rows_match_a_fresh_filtered_render() {
    let mut sweep = synthetic_sweep();
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let camera = Camera::at_lonlat(sweep.radar_lon as f64, sweep.radar_lat as f64, 8.5);
    let (center, scale) =
        camera.world_to_clip_uniform((GOLDEN_SIZE as f32, GOLDEN_SIZE as f32));
    let mut cb = MapCallback {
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
        radar_upload: Some(crate::app::to_upload(
            &sweep, &table, None, false, None, None, false,
        )),
        radar_relief: 1.0,
        radar_surface: false,
        draw_radar: true,
        overlay_upload: None,
        draw_overlay: false,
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


    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let (device, queue, _) = init_gpu(&rt).expect("no wgpu adapter");
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let target = new_target(&device, format, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let mut retained = RenderResources::new(&device, format);
    retained.render_once(&device, &queue, &view, &cb, clear_color());
    let before = read_target(&device, &queue, &target, GOLDEN_SIZE);
    let uploaded_bytes = || wxdata::stats::snapshot().iter().find(|(name, _)| *name == "radar_upload_bytes").unwrap().1;
    let prior_bytes = uploaded_bytes();
    // Clear a populated sector, insert at the seam, and change appearance together.
    for row in 70..100 { sweep.data[row * sweep.gate_count..(row + 1) * sweep.gate_count].fill(0); }
    sweep.data[..sweep.gate_count].fill(150);
    let mut upload = crate::app::to_upload(&sweep, &table, Some(15.0), true, None, None, false);
    let mut appearance = crate::radar_appearance::RadarAppearance { blend_width: 0.9, multipass: true, ..Default::default() };
    appearance.upper_bounds[Moment::Reflectivity.index()] = Some(70.0);
    appearance.apply_upload(&mut upload, Moment::Reflectivity);
    cb.radar_upload = Some(upload);
    retained.render_once(&device, &queue, &view, &cb, clear_color());
    let incremental = read_target(&device, &queue, &target, GOLDEN_SIZE);
    let incremental_bytes = uploaded_bytes() - prior_bytes;
    let before_full_bytes = uploaded_bytes();
    let mut fresh = RenderResources::new(&device, format);
    fresh.render_once(&device, &queue, &view, &cb, clear_color());
    let reference = read_target(&device, &queue, &target, GOLDEN_SIZE);
    let full_bytes = uploaded_bytes() - before_full_bytes;
    assert!(incremental_bytes < full_bytes, "sparse changes should upload fewer bytes than a fresh sweep");
    eprintln!("radar upload benchmark: incremental={incremental_bytes} bytes full={full_bytes} bytes");
    assert_ne!(before, reference, "fixture must visibly change");
    assert_eq!(incremental, reference, "row uploads must equal full texture uploads");
    // A uniform-only opacity update must work on retained textures and be reversible.
    let upload = cb.radar_upload.as_mut().unwrap();
    upload.lut_only = true;
    upload.sector_opacity = Some([0.0; 720]);
    retained.render_once(&device, &queue, &view, &cb, clear_color());
    let hidden = read_target(&device, &queue, &target, GOLDEN_SIZE);
    assert_ne!(hidden, reference, "opacity must visibly affect the rendered radar");
    cb.draw_radar = false;
    retained.render_once(&device, &queue, &view, &cb, clear_color());
    assert_eq!(hidden, read_target(&device, &queue, &target, GOLDEN_SIZE));
    cb.draw_radar = true;
    let mut sectors = [1.0; 720];
    sectors[360..].fill(0.0);
    cb.radar_upload.as_mut().unwrap().sector_opacity = Some(sectors);
    retained.render_once(&device, &queue, &view, &cb, clear_color());
    let mixed = read_target(&device, &queue, &target, GOLDEN_SIZE);
    let mut visible = 0;
    let mut faded = 0;
    for ((mixed, full), empty) in mixed.as_chunks::<4>().0.iter().zip(reference.as_chunks::<4>().0).zip(hidden.as_chunks::<4>().0) {
        if full != empty {
            assert!(mixed == full || mixed == empty, "sector opacity must classify each azimuth independently");
            visible += usize::from(mixed == full);
            faded += usize::from(mixed == empty);
        }
    }
    assert!(visible > 0 && faded > 0, "both sector classes must affect pixels");
    cb.radar_upload.as_mut().unwrap().sector_opacity = None;
    retained.render_once(&device, &queue, &view, &cb, clear_color());
    assert_eq!(reference, read_target(&device, &queue, &target, GOLDEN_SIZE), "clearing opacity must restore the original pixels");

}

#[test]
#[ignore = "gpu"]
fn gpu_precision_switch_and_partial_updates_match_full_render() {
    let mut sweep = synthetic_sweep();
    sweep.moment = Moment::Velocity;
    (sweep.value_min, sweep.value_max) = Moment::Velocity.value_range();
    let table = crate::colormap::default_table(Moment::Velocity).clone();
    let camera = Camera::at_lonlat(sweep.radar_lon as f64, sweep.radar_lat as f64, 8.5);
    let (center, scale) = camera.world_to_clip_uniform((GOLDEN_SIZE as f32, GOLDEN_SIZE as f32));
    let mut cb = MapCallback {
        pane: 0, retain_only_pane: None, live_pane_count: None, radar_preload: None, field_paint: None, camera_center: center, camera_scale: scale,
        globe: [0.0; 4],
        planar: [1.0, 0.0, 1.0, 0.0],
        world_per_pixel: camera.world_per_pixel() as f32, basemap_key: 0, vector_over_raster: false,
        new_tiles: Vec::new(), visible: Vec::new(),
        radar_upload: Some(crate::app::to_upload(&sweep, &table, None, false, None, None, false)),
        radar_relief: 1.0,
        radar_surface: false,
        draw_radar: true, overlay_upload: None, draw_overlay: false, warning_overlay: None, alert_opacity: 1.0,
        field_uploads: Vec::new(), field_draws: Vec::new(), clear_tiles: false, drop_tiles: Vec::new(),
        drop_fields: Vec::new(), new_vector_tiles: Vec::new(), visible_vector: Vec::new(), clear_vector: false,
        drop_vector_tiles: Vec::new(), wind_upload: None, wind: None,
    };
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let (device, queue, _) = init_gpu(&rt).expect("no wgpu adapter");
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let target = new_target(&device, format, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let mut retained = RenderResources::new(&device, format);
    retained.render_once(&device, &queue, &view, &cb, clear_color());
    cb.radar_upload = Some(crate::app::to_upload(&sweep, &table, None, true, None, None, false));
    retained.render_once(&device, &queue, &view, &cb, clear_color());
    let single = read_target(&device, &queue, &target, GOLDEN_SIZE);
    let mut two_stage = crate::app::to_upload(&sweep, &table, None, true, None, None, true);
    two_stage.uniform[19] = 1.0;
    cb.radar_upload = Some(two_stage);
    retained.render_once(&device, &queue, &view, &cb, clear_color());
    assert_ne!(single, read_target(&device, &queue, &target, GOLDEN_SIZE), "optional stages must visibly smooth this fixture");
    // Synthetic independently encoded physical values exercise the wider texture.
    sweep.data16 = Some(sweep.data.iter().map(|v| match *v { 0 => 0, 1 => 1, _ => {
        let value = sweep.value_min + (*v as f32 - 2.0) / 253.0 * (sweep.value_max - sweep.value_min) + 0.1;
        wxdata::level2::encode_display16(value, sweep.value_min, sweep.value_max)
    }}).collect());
    for partial in [false, true] {
        if partial { sweep.data16.as_mut().unwrap()[70 * sweep.gate_count..80 * sweep.gate_count].fill(0); }
        cb.radar_upload = Some(crate::app::to_upload(&sweep, &table, Some(15.0), true, Some((2.0, 1.0)), None, false));
        retained.render_once(&device, &queue, &view, &cb, clear_color());
        let incremental = read_target(&device, &queue, &target, GOLDEN_SIZE);
        let mut fresh = RenderResources::new(&device, format);
        fresh.render_once(&device, &queue, &view, &cb, clear_color());
        assert_eq!(incremental, read_target(&device, &queue, &target, GOLDEN_SIZE));
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_date_line_warning_only_covers_the_pacific() {
    use wxdata::overlay::{FeatureKind, GeoFeature};

    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let (device, queue, _) = init_gpu(&rt).unwrap();
    let sweep = synthetic_sweep();
    let palette = crate::colormap::default_table(Moment::Reflectivity).clone();
    let warning = GeoFeature {
        rings: vec![vec![[179.0, 50.0], [-179.0, 50.0], [-179.0, 52.0], [179.0, 52.0]]],
        fill: [255, 0, 0, 96],
        stroke: [255, 0, 0, 255],
        kind: FeatureKind::Warning,
        title: "Pacific warning".into(),
        detail: String::new(),
        alert: None,
    };
    let mesh = crate::overlay_build::build(&[warning], 6.0);
    for format in [wgpu::TextureFormat::Rgba8UnormSrgb, wgpu::TextureFormat::Rgba8Unorm] {
        let target = new_target(&device, format, GOLDEN_SIZE);
        let view = target.create_view(&Default::default());
        let mut resources = RenderResources::new(&device, format);
        for globe in [false, true] {
            for (lon, expected_alpha) in [(179.5, 96), (-179.5, 96), (0.0, 0)] {
                let mut camera = Camera::at_lonlat(lon, 51.0, 6.0);
                camera.globe = globe;
                let mut cb = performance_callback(&sweep, &palette, camera, false);
                cb.radar_upload = None;
                cb.draw_radar = false;
                cb.draw_overlay = true;
                cb.overlay_upload = Some(crate::render::OverlayUpload {
                    vertices: mesh.vertices.clone(),
                    indices: mesh.indices.clone(),
                });
                resources.render_once(&device, &queue, &view, &cb, wgpu::Color::TRANSPARENT);
                let rgba = read_target(&device, &queue, &target, GOLDEN_SIZE);
                let center = ((GOLDEN_SIZE / 2) * (GOLDEN_SIZE + 1) * 4 + 3) as usize;
                assert!(rgba[center].abs_diff(expected_alpha) <= 1, "{format:?}, globe={globe}, {lon}°: expected alpha {expected_alpha}, got {}", rgba[center]);
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_globe_field_matches_geographic_picking_and_clips_sky() {
    let vp = (GOLDEN_SIZE as f32, GOLDEN_SIZE as f32);
    let mut camera = Camera::at_lonlat(0.0, 0.0, 2.0);
    camera.globe = true;
    let (center, scale) = camera.world_to_clip_uniform(vp);
    let mut cb = MapCallback {
        pane: 0, retain_only_pane: None, live_pane_count: None, radar_preload: None, field_paint: None, camera_center: center, camera_scale: scale,
        globe: camera.globe_uniform(vp),
        planar: camera.planar_uniform(vp),
        world_per_pixel: camera.world_per_pixel() as f32, basemap_key: 0, vector_over_raster: false,
        new_tiles: Vec::new(), visible: Vec::new(),
        radar_upload: None,
        radar_relief: 1.0,
        radar_surface: false,
        draw_radar: false, overlay_upload: None, draw_overlay: false, warning_overlay: None, alert_opacity: 1.0,
        field_uploads: Vec::new(), field_draws: Vec::new(), clear_tiles: false, drop_tiles: Vec::new(),
        drop_fields: Vec::new(), new_vector_tiles: Vec::new(), visible_vector: Vec::new(), clear_vector: false,
        drop_vector_tiles: Vec::new(), wind_upload: None, wind: None,
    };
    cb.field_uploads.push((crate::render::FieldLayer::Mrms, crate::render::MrmsUpload {
        data: vec![255,0,0,255, 0,255,0,255, 0,0,255,255, 255,255,0,255].into(),
        rgba: true, nx: 2, ny: 2, world_min: [0.0,0.0], world_max: [1.0,1.0],
        uniform: [-180.0,85.0,180.0,-85.0,2.0,2.0,1.0,1.0,0.0,0.0,0.0,0.0],
        lut: vec![0; 1024],
    }));
    cb.field_draws.push((crate::render::FieldLayer::Mrms, 1.0));
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let (device, queue, _) = init_gpu(&rt).expect("no wgpu adapter");
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let target = new_target(&device, format, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let mut res = RenderResources::new(&device, format);
    res.render_once(&device, &queue, &view, &cb, clear_color());
    let pixels = read_target(&device, &queue, &target, GOLDEN_SIZE);
    let palette = [[255,0,0,255], [0,255,0,255], [0,0,255,255], [255,255,0,255]];
    let mut checked = 0;
    for y in (4..GOLDEN_SIZE-4).step_by(11) { for x in (4..GOLDEN_SIZE-4).step_by(13) {
        let pixel = &pixels[((y * GOLDEN_SIZE + x) * 4) as usize..][..4];
        if let Some(world) = camera.pick_world((x as f32 + 0.5, y as f32 + 0.5), vp) {
            let (lon, lat) = crate::render::mercator::world_to_lonlat(world.0, world.1);
            if lat.abs() >= 84.9 { continue; }
            let quadrant = usize::from(lon >= 0.0) + 2 * usize::from(lat < 0.0);
            assert_eq!(pixel, palette[quadrant], "geographic color at {x},{y}");
            checked += 1;
        } else { assert_ne!(pixel, palette[0]); assert_ne!(pixel, palette[1]); }
    } }
    assert!(checked > 100);
    // Raster tiles use the same geographic quadrants. Test the antimeridian
    // with a rotated camera, where mirrored far-side tiles used to overlap.
    camera = Camera::at_lonlat(179.0, 35.0, 2.0);
    camera.globe = true;
    (cb.camera_center, cb.camera_scale) = camera.world_to_clip_uniform(vp);
    cb.globe = camera.globe_uniform(vp);
    cb.field_uploads.clear();
    cb.field_draws.clear();
    cb.visible = crate::tiles::tile_cover(&camera, vp, 2, 0.0);
    cb.new_tiles = cb.visible.iter().map(|tile| {
        let quadrant = usize::from(tile.id.1 >= 2) + 2 * usize::from(tile.id.2 >= 2);
        crate::render::PendingTile { id: tile.id, style: 0, rgba: palette[quadrant].repeat(4), width: 2, height: 2 }
    }).collect();
    res.render_once(&device, &queue, &view, &cb, clear_color());
    let pixels = read_target(&device, &queue, &target, GOLDEN_SIZE);
    checked = 0;
    for y in (4..GOLDEN_SIZE-4).step_by(11) { for x in (4..GOLDEN_SIZE-4).step_by(13) {
        if let Some(world) = camera.pick_world((x as f32 + 0.5, y as f32 + 0.5), vp) {
            let (lon, lat) = crate::render::mercator::world_to_lonlat(world.0, world.1);
            // Leave the approximate tessellated limb and provider polar caps out.
            let radius = camera.globe_radius();
            let rho = ((x as f64 + 0.5 - vp.0 as f64 / 2.0).hypot(y as f64 + 0.5 - vp.1 as f64 / 2.0)) / radius;
            if rho > 0.95 || lat.abs() > 80.0 { continue; }
            let pixel = &pixels[((y * GOLDEN_SIZE + x) * 4) as usize..][..4];
            let quadrant = usize::from(lon >= 0.0) + 2 * usize::from(lat < 0.0);
            assert_eq!(pixel, palette[quadrant], "tile geographic color at {x},{y}: {lon},{lat}");
            checked += 1;
        }
    } }
    assert!(checked > 100);
    // A front-side vector polygon remains visible; its far-side counterpart
    // must not paint over it even though both project near the same screen point.
    let mut vertices = Vec::new();
    for (lon0, lat0, color) in [(179.0,35.0,[1.0,1.0,1.0,1.0]), (-1.0,-35.0,[1.0,0.0,1.0,1.0])] {
        for (dx,dy) in [(0.0,10.0), (10.0,-10.0), (-10.0,-10.0)] {
            let w = crate::render::mercator::lonlat_to_world(lon0+dx,lat0+dy);
            vertices.push(crate::render::OverlayVertex { world_low: [0.0; 2], world: [w.0 as f32,w.1 as f32], color, offset: [0.0;3] });
        }
    }
    cb.new_tiles.clear();
    cb.overlay_upload = Some(crate::render::OverlayUpload { vertices, indices: vec![0,1,2,3,4,5] });
    cb.draw_overlay = true;
    res.render_once(&device, &queue, &view, &cb, clear_color());
    let pixels = read_target(&device, &queue, &target, GOLDEN_SIZE);
    let offset = (((GOLDEN_SIZE / 2) * GOLDEN_SIZE + GOLDEN_SIZE / 2) * 4) as usize;
    assert_eq!(&pixels[offset..offset+4], &[255,255,255,255]);
    if let Ok(dir) = std::env::var("HOOKECHO_TEST_CAPTURE_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        image::save_buffer(std::path::Path::new(&dir).join("globe-gpu-validation.png"), &pixels, GOLDEN_SIZE, GOLDEN_SIZE, image::ColorType::Rgba8).unwrap();
    }
}

/// A loop frame and a palette drag must not rebuild GPU state that only ever changes shape.
///
/// Ten renders of the same-shaped sweep plus five palette generations: one texture set and
/// one tile-quad list, not fifteen of each. Run under lavapipe like the golden below.
#[test]
#[ignore = "gpu"]
fn gpu_loop_and_palette_drag_rebuild_nothing() {
    use wxdata::stats::Counter;
    let sweep = synthetic_sweep();
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let camera = Camera::at_lonlat(sweep.radar_lon as f64, sweep.radar_lat as f64, 8.5);
    let (center, scale) =
        camera.world_to_clip_uniform((GOLDEN_SIZE as f32, GOLDEN_SIZE as f32));
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let (device, queue, _adapter) = init_gpu(&rt).expect("GPU test requires a working adapter");
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut res = RenderResources::new(&device, format);
    let target = new_target(&device, format, GOLDEN_SIZE);
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());

    let counter = |c: Counter| {
        let label = wxdata::stats::Counter::LABELS[c as usize];
        wxdata::stats::snapshot()
            .into_iter()
            .find(|(l, _)| *l == label)
            .expect("counter")
            .1
    };
    let before = (
        counter(Counter::RadarTexturesBuilt),
        counter(Counter::TileQuadsBuilt),
    );

    // Ten loop frames (a new sweep each time, same shape), then five LUT-only uploads.
    for i in 0..15 {
        let lut_only = i >= 10;
        let mut cb = MapCallback {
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
            radar_upload: Some(crate::app::to_upload(
                &sweep, &table, None, false, None, None, lut_only,
            )),
            radar_relief: 1.0,
            radar_surface: false,
            draw_radar: true,
            overlay_upload: None,
            draw_overlay: false,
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
        cb.draw_radar = true;
        res.render_once(&device, &queue, &view, &cb, wgpu::Color::BLACK);
    }
    let built = counter(Counter::RadarTexturesBuilt) - before.0;
    let quads = counter(Counter::TileQuadsBuilt) - before.1;
    println!("radar_textures_built={built} tile_quads_built={quads} over 15 frames");
    assert_eq!(
        built, 1,
        "same-shaped sweeps write into the retained textures"
    );
    assert_eq!(quads, 1, "a still camera keeps its tile quads");
}

#[test]
#[ignore = "gpu"]
fn revisiting_a_loop_frame_reuses_its_gpu_texture_and_pixels() {
    use wxdata::stats::Counter;
    let a = synthetic_sweep();
    let mut b = synthetic_sweep();
    b.data.fill(200);
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let camera = Camera::at_lonlat(a.radar_lon as f64, a.radar_lat as f64, 8.5);
    let (center, scale) = camera.world_to_clip_uniform((GOLDEN_SIZE as f32, GOLDEN_SIZE as f32));
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let Ok((device, queue, _adapter)) = init_gpu(&rt) else { return; };
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut res = RenderResources::new(&device, format);
    let target = new_target(&device, format, GOLDEN_SIZE);
    let view = target.create_view(&Default::default());
    let counter = |c: Counter| wxdata::stats::snapshot()
        .into_iter().find(|(name, _)| *name == Counter::LABELS[c as usize]).unwrap().1;
    let make_callback = |sweep: &BinnedSweep| {
        let mut upload = crate::app::to_upload(sweep, &table, None, false, None, None, false);
        upload.cache_loop = true;
        MapCallback {
            pane: 0, retain_only_pane: None, live_pane_count: None, radar_preload: None, field_paint: None,
            camera_center: center, camera_scale: scale,
            globe: [0.0; 4], planar: [1.0, 0.0, 1.0, 0.0],
            world_per_pixel: camera.world_per_pixel() as f32,
            basemap_key: 0, vector_over_raster: false,
            new_tiles: Vec::new(), visible: Vec::new(), radar_upload: Some(upload),
            radar_relief: 1.0,
            radar_surface: false, draw_radar: true,
            overlay_upload: None, draw_overlay: false, warning_overlay: None, alert_opacity: 1.0,
            field_uploads: Vec::new(), field_draws: Vec::new(),
            clear_tiles: false, drop_tiles: Vec::new(), drop_fields: Vec::new(),
            new_vector_tiles: Vec::new(), visible_vector: Vec::new(),
            clear_vector: false, drop_vector_tiles: Vec::new(),
            wind_upload: None, wind: None,
        }
    };
    res.render_once(&device, &queue, &view, &make_callback(&a), clear_color());
    let first = read_target(&device, &queue, &target, GOLDEN_SIZE);
    let mut hold = make_callback(&a);
    hold.radar_upload = None;
    hold.radar_preload = make_callback(&b).radar_upload;
    res.render_once(&device, &queue, &view, &hold, clear_color());
    assert_eq!(read_target(&device, &queue, &target, GOLDEN_SIZE), first,
        "the staged sweep must not replace the visible one during the hold");
    let before_preload_hit = counter(Counter::RadarCacheHits);
    res.render_once(&device, &queue, &view, &make_callback(&b), clear_color());
    let changed = read_target(&device, &queue, &target, GOLDEN_SIZE);
    assert_eq!(counter(Counter::RadarCacheHits) - before_preload_hit, 1);
    let before_hits = counter(Counter::RadarCacheHits);
    res.render_once(&device, &queue, &view, &make_callback(&a), clear_color());
    let returned = read_target(&device, &queue, &target, GOLDEN_SIZE);
    assert_ne!(first, changed, "the fixture must visibly change between scans");
    assert_eq!(first, returned, "cached sweep must render the original pixels");
    assert_eq!(counter(Counter::RadarCacheHits) - before_hits, 1);
}


#[test]
#[ignore = "gpu"]
fn gpu_stroke_width_survives_zoom_without_reupload() {
    use crate::render::{OverlayUpload, OverlayVertex};
    let mut camera = Camera::at_lonlat(-97.0, 35.0, 7.0);
    let (center, scale) = camera.world_to_clip_uniform((200.0, 200.0));
    let mut cb = MapCallback {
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
        overlay_upload: None,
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
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (device, queue, _) = init_gpu(&rt).expect("no wgpu adapter");
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut res = RenderResources::new(&device, format);
    let target = new_target(&device, format, 200);
    let view = target.create_view(&Default::default());
    cb.overlay_upload = Some(OverlayUpload {
        vertices: [(-0.02, -2.0), (0.02, -2.0), (0.02, 2.0), (-0.02, 2.0)]
            .into_iter().map(|(x, y)| OverlayVertex { world_low: [0.0; 2],
                world: [(center[0] + x) as f32, center[1] as f32], color: [1.0; 4], offset: [0.0, y, 0.0],
            }).collect(),
        indices: vec![0, 1, 2, 0, 2, 3],
    });
    for zoom in [7.0, 9.25, 6.5, 12.0] {
        camera.zoom = zoom;
        let (center, scale) = camera.world_to_clip_uniform((200.0, 200.0));
        cb.camera_center = center;
        cb.camera_scale = scale;
        cb.world_per_pixel = camera.world_per_pixel() as f32;
        res.render_once(&device, &queue, &view, &cb, wgpu::Color::BLACK);
        cb.overlay_upload = None;
        let pixels = read_target(&device, &queue, &target, 200);
        let width = (0..200).filter(|&y| pixels[(y * 200 + 100) * 4] > 200).count();
        assert_eq!(width, 4, "stroke changed width at zoom {zoom}");
    }
}

#[test]
#[ignore = "gpu"]
fn gpu_building_height_lifts_roof_and_flat_mode_culls_it() {
    use crate::render::{OverlayUpload, OverlayVertex};
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (device, queue, _) = init_gpu(&rt).expect("no wgpu adapter");
    let size = GOLDEN_SIZE;
    let target = new_target(&device, wgpu::TextureFormat::Rgba8UnormSrgb, size);
    let view = target.create_view(&Default::default());
    let mut resources = RenderResources::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb);
    let mut camera = Camera::at_lonlat(-87.6278, 41.8819, 17.0);
    let sweep = synthetic_sweep();
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let mut cb = performance_callback(&sweep, &table, camera, false);
    cb.radar_upload = None;
    cb.draw_radar = false;
    cb.draw_overlay = true;
    let mut centroid = |metres: f32, pitch: f64| {
        camera.set_orientation(pitch, 0.0);
        let (center, scale) = camera.world_to_clip_uniform((size as f32, size as f32));
        cb.camera_center = center;
        cb.camera_scale = scale;
        cb.planar = camera.planar_uniform((size as f32, size as f32));
        cb.world_per_pixel = camera.world_per_pixel() as f32;
        let r = camera.world_per_pixel() as f32 * 10.0;
        let mark = -(metres + 1.0);
        let points = [(-r,-r),(r,-r),(r,r),(-r,r)];
        cb.overlay_upload = Some(OverlayUpload {
            vertices: points.into_iter().map(|(x,y)| OverlayVertex { world_low: [0.0; 2],
                world: [(center[0]+x as f64) as f32,(center[1]+y as f64) as f32],
                color: [1.0;4], offset: [0.0,0.0,mark],
            }).collect(),
            indices: vec![0,1,2,0,2,3],
        });
        resources.render_once(&device, &queue, &view, &cb, wgpu::Color::BLACK);
        let pixels = read_target(&device, &queue, &target, size);
        let mut total_y = 0.0;
        let mut lit = 0;
        for y in 0..size as usize {
            for x in 0..size as usize {
                if pixels[(y * size as usize + x) * 4] > 180 {
                    total_y += y as f32;
                    lit += 1;
                }
            }
        }
        (lit > 0).then_some(total_y / lit as f32)
    };
    let ground = centroid(0.0, 45.0).expect("pitched ground footprint");
    let roof = centroid(30.0, 45.0).expect("pitched 30-metre roof");
    assert!(roof < ground - 10.0, "roof must rise: ground={ground}, roof={roof}");
    assert!(centroid(30.0, 0.0).is_none(), "flat mode culls extrusion geometry");
}

/// Golden-image test for the radar render pipeline. Run with
/// `HOOKECHO_GPU_FALLBACK=1 cargo test -p hookecho -- --ignored gpu` so the
/// software (lavapipe) adapter is used — the golden is authored under lavapipe.
#[test]
#[ignore = "gpu"]
fn gpu_golden_radar_snapshot() {
    let sweep = synthetic_sweep();
    // The checked-in GPU fixture was captured with the RadarOmega color table.
    let table = crate::colormap::builtin_alt(Moment::Reflectivity, "RadarOmega").unwrap();
    let camera = Camera::at_lonlat(sweep.radar_lon as f64, sweep.radar_lat as f64, 8.5);
    let (center, scale) =
        camera.world_to_clip_uniform((GOLDEN_SIZE as f32, GOLDEN_SIZE as f32));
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
        radar_upload: Some(crate::app::to_upload(
            &sweep, &table, None, false, None, None, false,
        )),
        radar_relief: 1.0,
        radar_surface: false,
        draw_radar: true,
        overlay_upload: None,
        draw_overlay: false,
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

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let (device, queue, adapter) = init_gpu(&rt).expect("no wgpu adapter");
    println!("adapter: {}", adapter.get_info().name);
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut res = RenderResources::new(&device, format);
    let target = new_target(&device, format, GOLDEN_SIZE);
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    res.render_once(
        &device,
        &queue,
        &view,
        &cb,
        wgpu::Color {
            r: 0.05,
            g: 0.05,
            b: 0.08,
            a: 1.0,
        },
    );
    let actual = read_target(&device, &queue, &target, GOLDEN_SIZE);

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let golden = dir.join(GOLDEN);
    let dump = dir.join("../../target/snapshot_base_actual.png");
    let write_actual = || {
        if let Some(p) = dump.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        image::save_buffer(
            &dump,
            &actual,
            GOLDEN_SIZE,
            GOLDEN_SIZE,
            image::ColorType::Rgba8,
        )
        .expect("write actual png");
    };

    if !golden.exists() {
        write_actual();
        println!(
            "SKIP: golden {} missing — wrote actual to {}. Generate it under lavapipe \
             (mesa-vulkan-drivers + HOOKECHO_GPU_FALLBACK=1) and check it in.",
            golden.display(),
            dump.display()
        );
        return;
    }

    let expected = image::open(&golden).expect("decode golden").to_rgba8();
    assert_eq!(
        (expected.width(), expected.height()),
        (GOLDEN_SIZE, GOLDEN_SIZE),
        "golden has the wrong dimensions"
    );
    // Per-channel delta ≤ 8, failing pixels ≤ 0.5% — absorbs driver rounding without
    // letting a real render regression through.
    let bad = expected
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(actual.as_chunks::<4>().0)
        .filter(|(e, a)| {
            e.iter()
                .zip(a.iter())
                .any(|(x, y)| (*x as i16 - *y as i16).abs() > 8)
        })
        .count();
    let total = (GOLDEN_SIZE * GOLDEN_SIZE) as usize;
    if bad * 200 > total {
        write_actual();
        panic!(
            "golden mismatch: {bad}/{total} pixels off (> 0.5%); actual written to {}",
            dump.display()
        );
    }
}    /// Synthetic surfaces must agree with CPU inverse picking after perspective interpolation.
#[test]
#[ignore = "gpu"]
fn gpu_pitched_raster_field_radar_and_strokes_follow_picking() {
    let vp=(GOLDEN_SIZE as f32,GOLDEN_SIZE as f32);
    let rt=tokio::runtime::Runtime::new().unwrap();
    let (device,queue,_)=init_gpu(&rt).expect("no wgpu adapter");
    let format=wgpu::TextureFormat::Rgba8UnormSrgb;
    let target=new_target(&device,format,GOLDEN_SIZE);
    let view=target.create_view(&Default::default());
    let mut res=RenderResources::new(&device,format);
    let sweep=synthetic_sweep();
    let table=crate::colormap::default_table(Moment::Reflectivity).clone();
    let palette=[[255u8,0,0,255],[0,255,0,255],[0,0,255,255],[255,255,0,255]];
    let mut camera=Camera::at_lonlat(0.0,0.0,4.0);
    let mut cb=performance_callback(&sweep,&table,camera,false);
    cb.radar_upload=None;cb.draw_radar=false;
    // All four field quadrants cover the viewport, including near-plane-clipped vertices.
    cb.field_uploads.push((crate::render::FieldLayer::Mrms,crate::render::MrmsUpload {
        data:palette.concat().into(),rgba:true,nx:2,ny:2,world_min:[0.0,0.0],world_max:[1.0,1.0],
        uniform:[-180.0,85.0,180.0,-85.0,2.0,2.0,1.0,1.0,0.0,0.0,0.0,0.0],lut:vec![0;1024],
    }));
    for pitch in [0.0,30.0,60.0] { for bearing in [0.0,45.0,90.0,210.0] {
        camera.set_orientation(pitch,bearing);
        (cb.camera_center,cb.camera_scale)=camera.world_to_clip_uniform(vp);
        cb.planar=camera.planar_uniform(vp);
        cb.field_draws=vec![(crate::render::FieldLayer::Mrms,1.0)];
        cb.visible.clear();
        res.render_once(&device,&queue,&view,&cb,wgpu::Color::BLACK);
        cb.field_uploads.clear();
        let field=read_target(&device,&queue,&target,GOLDEN_SIZE);
        // Raster source uses 2x2 tiles so its UVs, rather than just the quad outline, matter.
        cb.field_draws.clear();
        cb.visible=vec![crate::render::VisibleTile {id:(0,0,0),world_min:[0.0,0.0],world_max:[1.0,1.0]}];
        cb.new_tiles=vec![crate::render::PendingTile {id:(0,0,0),style:0,rgba:palette.concat(),width:2,height:2}];
        res.render_once(&device,&queue,&view,&cb,wgpu::Color::BLACK);
        cb.new_tiles.clear();
        let raster=read_target(&device,&queue,&target,GOLDEN_SIZE);
        for y in (5..GOLDEN_SIZE-5).step_by(11) { for x in (5..GOLDEN_SIZE-5).step_by(13) {
            let world=camera.pick_world((x as f32+0.5,y as f32+0.5),vp).unwrap();
            let quadrant=usize::from(world.0>=0.5)+2*usize::from(world.1>=0.5);
            if (world.0-0.5).abs()<0.0002 || (world.1-0.5).abs()<0.0002 {continue;}
            let at=((y*GOLDEN_SIZE+x)*4) as usize;
            assert_eq!(&field[at..at+4],palette[quadrant],"field {pitch}/{bearing} at {x},{y}");
            // Bilinear raster filtering is expected; compare its analytic bilinear UV value.
            let u=(world.0*2.0-0.5).clamp(0.0,1.0) as f32;
            let v=(world.1*2.0-0.5).clamp(0.0,1.0) as f32;
            for channel in 0..3 {
                let linear=(palette[0][channel] as f32*(1.0-u)+palette[1][channel] as f32*u)*(1.0-v)
                    +(palette[2][channel] as f32*(1.0-u)+palette[3][channel] as f32*u)*v;
                let l=linear/255.0;
                let srgb=if l<=0.0031308 {12.92*l} else {1.055*l.powf(1.0/2.4)-0.055};
                assert!((raster[at+channel] as f32-srgb*255.0).abs()<3.0,"raster {pitch}/{bearing} at {x},{y}: {:?}",&raster[at..at+4]);
            }
        } }
    } }
    // A solid polar radar disk must still put its range boundary at the picked location.
    camera=Camera::at_lonlat(-97.0,35.0,8.5);
    camera.set_orientation(60.0,47.0);
    cb=performance_callback(&sweep,&table,camera,false);
    let upload=cb.radar_upload.as_mut().unwrap();
    upload.data.fill(128);upload.lut=[255u8,0,0,255].repeat(256*3);
    res.render_once(&device,&queue,&view,&cb,wgpu::Color::BLACK);
    let radar=read_target(&device,&queue,&target,GOLDEN_SIZE);
    let mut checked=0;
    for y in (4..GOLDEN_SIZE-4).step_by(7) { for x in (4..GOLDEN_SIZE-4).step_by(7) {
        let world=camera.pick_world((x as f32+0.5,y as f32+0.5),vp).unwrap();
        let (lon,lat)=crate::render::mercator::world_to_lonlat(world.0,world.1);
        let (range,_)=crate::geo::great_circle([-97.0,35.0],[lon,lat]);
        if (range-2.125).abs()<0.2 || (range-52.125).abs()<0.2 {continue;}
        let at=((y*GOLDEN_SIZE+x)*4) as usize;
        assert_eq!(radar[at]>200,(2.125..52.125).contains(&range),"radar at {x},{y}: {range} km");
        checked+=1;
    } }
    assert!(checked>100);
    // Keep the centerline geographic and its 4px width constant under rotation/pitch.
    camera=Camera::at_lonlat(0.0,0.0,8.0);
    cb=performance_callback(&sweep,&table,camera,false);cb.radar_upload=None;cb.draw_radar=false;cb.draw_overlay=true;
    let center=cb.camera_center;
    cb.overlay_upload=Some(crate::render::OverlayUpload {
        vertices:[(-0.02,-2.0),(0.02,-2.0),(0.02,2.0),(-0.02,2.0)].into_iter().map(|(x,y)| crate::render::OverlayVertex { world_low: [0.0; 2],
            world:[(center[0]+x) as f32,center[1] as f32],color:[1.0;4],offset:[0.0,y,0.0],
        }).collect(),indices:vec![0,1,2,0,2,3],
    });
    for (pitch,bearing) in [(0.0,0.0),(60.0,0.0),(60.0,90.0),(45.0,45.0)] {
        camera.set_orientation(pitch,bearing);cb.planar=camera.planar_uniform(vp);
        res.render_once(&device,&queue,&view,&cb,wgpu::Color::BLACK);cb.overlay_upload=None;
        let pixels=read_target(&device,&queue,&target,GOLDEN_SIZE);
        let tangent=camera.heading_on_screen(camera.center,90.0,vp);
        let normal=(-tangent.1,tangent.0);
        let width=(-9..=9).filter(|d| {
            let x=(100.0+normal.0*(*d as f32)) as usize;
            let y=(100.0+normal.1*(*d as f32)) as usize;
            pixels[(y*GOLDEN_SIZE as usize+x)*4]>200
        }).count();
        assert!((3..=5).contains(&width),"stroke width {width} at {pitch}/{bearing}, normal {normal:?}, row {:?}",(85..115).map(|x|pixels[(100*GOLDEN_SIZE as usize+x)*4]).collect::<Vec<_>>());
    }
}
