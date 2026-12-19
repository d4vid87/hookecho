//! Cross sections and constant-altitude slices of radar volumes.

use super::gpu::{init_gpu, read_target};
use super::size;
use wxdata::level2::{self, Moment};

/// Reconstruct a vertical cross-section for `site` along `a`→`b` (`(lon,lat)`) and save the panel
/// PNG. Prints coverage stats.
pub fn run_xsection(
    site: &str,
    a: (f64, f64),
    b: (f64, f64),
    out_path: &str,
) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let scan = rt.block_on(async {
        let mut day = chrono::Utc::now().date_naive();
        for _ in 0..3 {
            match level2::download_latest_scan(site, day).await {
                Ok(s) => return Ok(s),
                Err(_) => day = day.pred_opt().unwrap(),
            }
        }
        anyhow::bail!("no volume for {site}")
    })?;

    // Bin every reflectivity tilt, then reconstruct the section.
    let elevs = level2::elevation_angles(&scan);
    let sweeps: Vec<_> = (0..elevs.len())
        .filter_map(|t| level2::bin_scan_opts(&scan, Moment::Reflectivity, t, false).ok())
        .collect();
    let xs = wxdata::xsection::build(&sweeps, a, b, 300, 120, 18.0)
        .ok_or_else(|| anyhow::anyhow!("no sweeps to build cross-section"))?;
    let filled = xs.dbz.iter().filter(|c| c.is_some()).count();
    let vmax = xs.dbz.iter().flatten().cloned().fold(f32::MIN, f32::max);
    println!(
        "cross-section {} tilts, {}x{} panel, length {:.0} km, filled {}/{}, max {:.1} dBZ",
        sweeps.len(),
        xs.cols,
        xs.rows,
        xs.length_km,
        filled,
        xs.cols * xs.rows,
        vmax
    );

    let table = crate::colormap::default_table(Moment::Reflectivity);
    let img = crate::ui::xsection_window::to_image(&xs, table);
    let buf: Vec<u8> = img
        .pixels
        .iter()
        .flat_map(|p| [p.r(), p.g(), p.b(), p.a()])
        .collect();
    image::save_buffer(
        out_path,
        &buf,
        xs.cols as u32,
        xs.rows as u32,
        image::ColorType::Rgba8,
    )?;
    println!("wrote {out_path}");
    Ok(())
}

/// Build the 3D reflectivity volume for `site` and raymarch it from a fixed orbit camera to a PNG.
/// Fetch a volume, slice a CAPPI at `alt_km`, print filled-cell count, and save the slice PNG.
pub fn run_cappi(site: &str, alt_km: f32, out_path: &str) -> anyhow::Result<()> {
    const N: usize = 256;
    const HALF_KM: f32 = 150.0;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let scan = rt.block_on(async {
        let mut day = chrono::Utc::now().date_naive();
        for _ in 0..3 {
            match level2::download_latest_scan(site, day).await {
                Ok(s) => return Ok(s),
                Err(_) => day = day.pred_opt().unwrap(),
            }
        }
        anyhow::bail!("no volume for {site}")
    })?;
    let elevs = level2::elevation_angles(&scan);
    let sweeps: Vec<_> = (0..elevs.len())
        .filter_map(|t| level2::bin_scan_opts(&scan, Moment::Reflectivity, t, false).ok())
        .collect();
    let c = wxdata::volume3d::cappi(&sweeps, alt_km, N, HALF_KM)
        .ok_or_else(|| anyhow::anyhow!("no sweeps for CAPPI"))?;
    let filled = c.dbz.iter().filter(|v| v.is_some()).count();
    println!(
        "CAPPI {site} @ {alt_km:.1} km  {N}x{N}  filled {}/{}",
        filled,
        c.dbz.len()
    );
    let table = crate::colormap::default_table(Moment::Reflectivity);
    let img = crate::ui::cappi_window::to_image(&c, table);
    let rgba: Vec<u8> = img
        .pixels
        .iter()
        .flat_map(|p| [p.r(), p.g(), p.b(), p.a()])
        .collect();
    image::save_buffer(out_path, &rgba, N as u32, N as u32, image::ColorType::Rgba8)?;
    println!("wrote {out_path}");
    Ok(())
}

pub fn run_3d(site: &str, out_path: &str, threshold_dbz: Option<f32>) -> anyhow::Result<()> {
    const N: usize = 192;
    const NZ: usize = 48;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let scan = rt.block_on(async {
        let mut day = chrono::Utc::now().date_naive();
        for _ in 0..3 {
            match level2::download_latest_scan(site, day).await {
                Ok(s) => return Ok(s),
                Err(_) => day = day.pred_opt().unwrap(),
            }
        }
        anyhow::bail!("no volume for {site}")
    })?;

    let elevs = level2::elevation_angles(&scan);
    let sweeps: Vec<_> = (0..elevs.len())
        .filter_map(|t| level2::bin_scan_opts(&scan, Moment::Reflectivity, t, false).ok())
        .collect();
    let v3 = wxdata::volume3d::build(&sweeps, N, NZ, 150.0, 18.0)
        .ok_or_else(|| anyhow::anyhow!("no sweeps for 3D volume"))?;
    let filled = v3.data.iter().filter(|&&b| b >= 2).count();
    println!(
        "3D volume {} tilts, {}x{}x{}, filled voxels {}/{}",
        sweeps.len(),
        v3.n,
        v3.n,
        v3.nz,
        filled,
        v3.data.len()
    );

    let table = crate::colormap::default_table(Moment::Reflectivity);
    let (v3_min, v3_max) = (v3.value_min, v3.value_max);
    let lut = crate::colormap::bake_lut(table, (v3_min, v3_max), None).to_vec();
    let upload = crate::render3d::Volume3dUpload {
        data: v3.data,
        n: v3.n as u32,
        nz: v3.nz as u32,
        lut,
    };
    let view = crate::render3d::View3d {
        threshold_idx: match threshold_dbz {
            Some(dbz) => crate::render3d::threshold_index(dbz, (v3_min, v3_max)),
            None => 2.0,
        },
        ..Default::default()
    };
    let uniform =
        crate::render3d::orbit_uniform(
            30.0, 25.0, 3.0, 1.0, N as u32, NZ as u32, 256, view, false, &[],
        );

    let (device, queue, adapter) = init_gpu(&rt)?;
    println!("adapter: {}", adapter.get_info().name);
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut res = crate::render3d::Volume3dResources::new(&device, format);
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("headless_3d_target"),
        size: wgpu::Extent3d {
            width: size(),
            height: size(),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    res.render_once(
        &device,
        &queue,
        &view,
        &upload,
        uniform,
        wgpu::Color {
            r: 0.03,
            g: 0.03,
            b: 0.05,
            a: 1.0,
        },
    );

    let rgba = read_target(&device, &queue, &target, size());
    image::save_buffer(out_path, &rgba, size(), size(), image::ColorType::Rgba8)?;
    // Echo pixels = those differing from the uniform sRGB background clear (~48,48,63).
    let echo = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| {
            (p[0] as i16 - 48).abs() + (p[1] as i16 - 48).abs() + (p[2] as i16 - 63).abs() > 30
        })
        .count();
    println!("wrote {out_path}  ({echo} echo pixels over background)");
    // With no threshold set, an empty image means a broken pipeline rather than a quiet day: the
    // volume above already reported filled voxels. With one set, empty is a legitimate answer —
    // there may simply be no 45 dBZ core out there.
    if echo == 0 && threshold_dbz.is_none() {
        anyhow::bail!("raymarch produced no echo pixels");
    }
    Ok(())
}
