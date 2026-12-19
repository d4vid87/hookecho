//! Radar sweeps, cell analysis and multi-pane diagnostics.

use super::gpu::{draw_and_read, init_gpu, render_to_png, save_rgba};
use super::size;
use crate::render::{mercator::Camera, MapCallback, RenderResources};
use wxdata::level2::{self, Moment};

/// Verify the multi-pane render path: prepare two panes with different cameras (pane 1 last),
/// then draw each. Proves per-pane camera state survives the all-prepare-then-paint order — the
/// core U9 correctness risk. Writes two PNGs and asserts pane 0 is unaffected by pane 1's prepare.
pub fn run_multipane(site: &str, out_a: &str, out_b: &str) -> anyhow::Result<()> {
    use crate::render::MapCallback;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let sweep = rt.block_on(async {
        let day = chrono::Utc::now().date_naive();
        for d in 0..3 {
            let day = day.checked_sub_days(chrono::Days::new(d)).unwrap_or(day);
            if let Ok(scan) = level2::download_latest_scan(site, day).await {
                return level2::bin_scan(&scan, Moment::Reflectivity, 0);
            }
        }
        anyhow::bail!("no volume for {site}")
    })?;
    let table = crate::colormap::default_table(Moment::Reflectivity).clone();
    let vp = (size() as f32, size() as f32);

    // Pane 0 centered on the radar; pane 1 offset well to the east (different camera).
    let cam_a = Camera::at_lonlat(sweep.radar_lon as f64, sweep.radar_lat as f64, 7.0);
    let cam_b = Camera::at_lonlat(sweep.radar_lon as f64 + 2.5, sweep.radar_lat as f64, 7.0);
    let mk = |pane: u32, cam: &Camera| {
        let (center, scale) = cam.world_to_clip_uniform(vp);
        MapCallback {
            pane,
            retain_only_pane: None, live_pane_count: None,
            radar_preload: None,
            field_paint: None,
            camera_center: center,
            camera_scale: scale,
            globe: [0.0; 4],
            planar: [1.0, 0.0, 1.0, 0.0],
            world_per_pixel: cam.world_per_pixel() as f32,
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
        }
    };

    let (device, queue, _adapter) = init_gpu(&rt)?;
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut res = RenderResources::new(&device, format);

    // Prepare BOTH panes (pane 1 last) before drawing either — the clobber test.
    res.prepare_pane(&device, &queue, &mk(0, &cam_a));
    res.prepare_pane(&device, &queue, &mk(1, &cam_b));

    let a = draw_and_read(&device, &queue, &res, 0);
    let b = draw_and_read(&device, &queue, &res, 1);
    save_rgba(&a, out_a)?;
    save_rgba(&b, out_b)?;

    // Reference: pane 0 alone in a fresh renderer.
    let mut res2 = RenderResources::new(&device, format);
    res2.prepare_pane(&device, &queue, &mk(0, &cam_a));
    let a_ref = draw_and_read(&device, &queue, &res2, 0);

    let identical = a == a_ref;
    let differ = a != b;
    println!("pane0 unaffected by pane1 prepare: {identical}; pane0 != pane1: {differ}");
    anyhow::ensure!(identical, "FAIL: pane 0 was clobbered by pane 1's prepare");
    anyhow::ensure!(
        differ,
        "FAIL: panes with different cameras rendered identically"
    );
    println!("multi-pane render PASS");
    Ok(())
}

/// Fetch + decode + project Level 3 storm cells for `site` and print them (verifies the
/// bucket fetch, the from-scratch L3 decoder, and lon/lat projection windowless).
pub fn run_cells(site: &str) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let cells = rt.block_on(async {
        let http = reqwest::Client::new();
        wxdata::level3::fetch_cells(&http, site).await
    });
    println!("{site}: {} storm cells", cells.len());
    let f = |v: Option<f32>| v.map(|x| format!("{x:.1}")).unwrap_or_else(|| "—".into());
    let i = |v: Option<i32>| v.map(|x| x.to_string()).unwrap_or_else(|| "—".into());
    for c in cells.iter().take(16) {
        println!(
            "  {:<3} {:?} {:.3},{:.3}  mvt {}°/{}kt  dBZ {}@{}kft  top {} base {}{}  VIL {}  POH {}/{} hail {}in  TVS {} meso {}  err {}/{}",
            if c.id.is_empty() { "—" } else { &c.id },
            c.kind, c.lat, c.lon,
            f(c.mvt_deg), f(c.mvt_kt),
            f(c.max_dbz), f(c.max_dbz_hgt_kft),
            f(c.top_kft), if c.base_below { "<" } else { "" }, f(c.base_kft),
            f(c.vil),
            i(c.poh), i(c.posh), f(c.hail_in),
            c.tvs.as_deref().unwrap_or("—"), c.meso.as_deref().unwrap_or("—"),
            f(c.fcst_err_nm), f(c.mean_err_nm),
        );
        for tp in &c.track {
            println!("        T+{:>2}m  {:.3},{:.3}", tp.minutes, tp.lat, tp.lon);
        }
        if !c.past_track.is_empty() {
            println!("        past: {} pts", c.past_track.len());
        }
    }
    Ok(())
}

/// Multi-radar mosaic verify: pick the radars covering a box around `site`, fetch each one's N0B,
/// composite them, and print the grid plus what went into it. Proves the whole F2 path — site
/// selection, L3 decode, nearest-radar compositing — against live data without a GPU.
pub fn run_mosaic(site: &str) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let s = wxdata::sites::site_by_id(site)
        .ok_or_else(|| anyhow::anyhow!("unknown radar site {site}"))?;
    let (lon, lat) = (s.longitude as f64, s.latitude as f64);
    // ~2.5° box, which is roughly a regional view at zoom 7.
    let sites =
        wxdata::mosaic::sites_for_view(Some(site), lon - 2.5, lat - 2.5, lon + 2.5, lat + 2.5, 6);
    println!("{site}: mosaic over {sites:?}");
    let m = rt
        .block_on(async {
            let http = reqwest::Client::new();
            wxdata::mosaic::fetch(&http, &sites).await
        })
        .ok_or_else(|| anyhow::anyhow!("no N0B came back for any of {sites:?}"))?;
    let f = &m.field;
    let data = f.values.iter().filter(|v| !v.is_nan()).count();
    let max = f.values.iter().cloned().fold(f32::MIN, f32::max);
    println!(
        "  contributed: {}
  grid {}x{}  lon {:.2}..{:.2}  lat {:.2}..{:.2}",
        m.provenance.sites.join(", "),
        f.nx,
        f.ny,
        f.lon_west,
        f.lon_east,
        f.lat_south,
        f.lat_north
    );
    println!(
        "  {data} cells with data ({:.1}%), max {max:.1} dBZ, oldest scan {}",
        100.0 * data as f64 / (f.nx * f.ny) as f64,
        m.oldest.format("%Y-%m-%d %H:%M:%SZ")
    );
    anyhow::ensure!(data > 0, "composite is entirely empty");
    Ok(())
}

/// TDS verify: download the latest dual-pol volume, bin reflectivity + CC at the lowest tilt, run
/// the debris-signature detector, and print any hits. Proves the detection pipeline on real data.
pub fn run_tds(site: &str) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let (z, cc, vel) = rt.block_on(async {
        let scan = level2::download_latest_scan(site, chrono::Utc::now().date_naive()).await?;
        let z = level2::bin_scan(&scan, Moment::Reflectivity, 0)?;
        let cc = level2::bin_scan(&scan, Moment::CorrelationCoefficient, 0)?;
        let vel = level2::bin_scan_opts(&scan, Moment::Velocity, 0, true)?;
        anyhow::Ok((z, cc, vel))
    })?;
    println!(
        "{site}: Z {}x{} @ {:.2}°, CC {}x{} @ {:.2}°",
        z.az_bins, z.gate_count, z.elevation_deg, cc.az_bins, cc.gate_count, cc.elevation_deg
    );
    let hits = wxdata::tds::detect(&z, &cc, &vel, 0.80, 40.0, 150.0, 4);
    println!(
        "TDS clusters (CC<0.80, Z>=40 dBZ, >=4 gates, nearby rotation): {}",
        hits.len()
    );
    for h in hits.iter().take(8) {
        println!(
            "  {:.3},{:.3}  {} gates  min CC {:.2}",
            h.lat, h.lon, h.gates, h.min_cc
        );
    }
    Ok(())
}

/// Dual-pol signature verify: download the latest volume and run all three of the
/// [`wxdata::dualpol`] detectors on it — three-body scatter spikes at the lowest tilt, ZDR columns
/// through every tilt, and the CC bright band. `h0_km` is the freezing level above radar level;
/// there is no model fetch here, so it is a CLI argument.
pub fn run_dualpol(site: &str, h0_km: f64) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let (z0, cc0, zdr_tilts, z_tilts, cc_tilts) = rt.block_on(async {
        let scan = level2::download_latest_scan(site, chrono::Utc::now().date_naive()).await?;
        let n = level2::elevation_angles(&scan).len();
        let z0 = level2::bin_scan(&scan, Moment::Reflectivity, 0)?;
        let cc0 = level2::bin_scan(&scan, Moment::CorrelationCoefficient, 0)?;
        let take = |m: Moment| -> Vec<wxdata::level2::BinnedSweep> {
            (0..n)
                .filter_map(|t| level2::bin_scan(&scan, m, t).ok())
                .collect()
        };
        anyhow::Ok((
            z0,
            cc0,
            take(Moment::DifferentialReflectivity),
            take(Moment::Reflectivity),
            take(Moment::CorrelationCoefficient),
        ))
    })?;
    println!(
        "{site}: {} ZDR tilts, {} Z tilts, {} CC tilts; freezing level {h0_km:.1} km ARL",
        zdr_tilts.len(),
        z_tilts.len(),
        cc_tilts.len()
    );

    let spikes = wxdata::dualpol::tbss(&z0, &cc0, 60.0, 20.0, 0.8, 4.0, 150.0);
    println!(
        "TBSS (hail spikes) at {:.2}deg: {}",
        z0.elevation_deg,
        spikes.len()
    );
    for h in spikes.iter().take(8) {
        println!(
            "  {:.3},{:.3}  core {:.0} dBZ  spike {:.1} km  min CC {:.2}",
            h.lat, h.lon, h.core_dbz, h.len_km, h.min_cc
        );
    }

    let columns = wxdata::dualpol::zdr_columns(&zdr_tilts, &z_tilts, h0_km, 1.0, 1.0, 40.0, 100.0);
    println!(
        "ZDR columns (>1 dB, >=1 km above the freezing level): {}",
        columns.len()
    );
    for h in columns.iter().take(8) {
        println!(
            "  {:.3},{:.3}  depth {:.1} km  top {:.1} km  max {:.1} dB",
            h.lat, h.lon, h.depth_km, h.top_km, h.max_zdr
        );
    }

    // The low tilts see the band only at long range, where the beam is too wide to say anything.
    let mid: Vec<wxdata::level2::BinnedSweep> = cc_tilts
        .into_iter()
        .filter(|s| (2.0..=10.0).contains(&s.elevation_deg))
        .collect();
    let mid_z: Vec<wxdata::level2::BinnedSweep> = z_tilts
        .iter()
        .filter(|s| (2.0..=10.0).contains(&s.elevation_deg))
        .cloned()
        .collect();
    match wxdata::dualpol::bright_band(&mid, &mid_z, 6.0) {
        Some(bb) => println!(
            "bright band: {:.2} km ARL, mean CC {:.2}, {} gates",
            bb.height_km, bb.mean_cc, bb.samples
        ),
        None => println!("bright band: none found (no melting layer in view, or clean CC)"),
    }
    Ok(())
}

/// Rule verify: run the user's own alert rules against the latest volume and say, for each one,
/// whether it would fire and why not if it wouldn't.
///
/// A rule that never goes off is indistinguishable from a rule that is wrong, and waiting for
/// real weather to find out is a bad way to learn that a threshold was set too high. This replays
/// the scan triggers against a live scan and prints the verdict.
///
/// ponytail: scan triggers only. ProbSevere and lightning density need their national feeds
/// polling, which is the app's job, not a one-shot verifier's.
pub fn run_rules(site: &str) -> anyhow::Result<()> {
    use crate::rules::Detection;
    use crate::settings::RuleTrigger as T;

    let settings = crate::settings::Settings::load();
    let rules: Vec<&crate::settings::AlertRule> = settings.alert_rules.iter().collect();
    if rules.is_empty() {
        println!("no rules configured (Ctrl+K ▸ \"Alert rules…\")");
        return Ok(());
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let (z, cc, vel, zdr_tilts, z_tilts) = rt.block_on(async {
        let scan = level2::download_latest_scan(site, chrono::Utc::now().date_naive()).await?;
        let n = level2::elevation_angles(&scan).len();
        let take = |m: Moment| -> Vec<wxdata::level2::BinnedSweep> {
            (0..n)
                .filter_map(|t| level2::bin_scan(&scan, m, t).ok())
                .collect()
        };
        anyhow::Ok((
            level2::bin_scan(&scan, Moment::Reflectivity, 0)?,
            level2::bin_scan(&scan, Moment::CorrelationCoefficient, 0)?,
            level2::bin_scan_opts(&scan, Moment::Velocity, 0, true)?,
            take(Moment::DifferentialReflectivity),
            take(Moment::Reflectivity),
        ))
    })?;
    println!(
        "{site}: {} tilts, lowest {:.2}°",
        z_tilts.len(),
        z.elevation_deg
    );

    let d = &settings.detectors;
    let tds = wxdata::tds::detect(&z, &cc, &vel, 0.80, 40.0, 150.0, 4);
    let tbss = wxdata::dualpol::tbss(&z, &cc, d.tbss_core_dbz, 20.0, 0.8, 4.0, 150.0);
    // No model freezing level out here; 4 km ARL is the usual warm-season figure and the same
    // default `--headless-dualpol` takes.
    let zdr = wxdata::dualpol::zdr_columns(
        &zdr_tilts,
        &z_tilts,
        4.0,
        d.zdr_min_db,
        d.zdr_min_depth_km,
        40.0,
        100.0,
    );
    // Same thresholds the app's own couplet layer uses, so the verdict matches the app.
    let couplets = wxdata::rotation::detect(&vel, 25.0, 15.0, 150.0, 3);
    println!(
        "detections: {} TDS, {} TBSS, {} ZDR columns, {} couplets",
        tds.len(),
        tbss.len(),
        zdr.len(),
        couplets.len()
    );

    for rule in rules {
        let label = format!("{} [{}]", rule.title(), rule.trigger.label());
        if !rule.enabled {
            println!("  {label}: disabled");
            continue;
        }
        if !rule.trigger.is_scan() {
            println!("  {label}: needs a live feed — not replayable here");
            continue;
        }
        if !crate::rules::place_exists(&rule.place, &settings) {
            println!("  {label}: its place no longer exists — can never fire");
            continue;
        }
        let hits: Vec<Detection> = match rule.trigger {
            T::Tds => tds.iter().map(|h| Detection::at(h.lon, h.lat)).collect(),
            T::Tbss => tbss.iter().map(|h| Detection::at(h.lon, h.lat)).collect(),
            T::ZdrColumn => zdr.iter().map(|h| Detection::at(h.lon, h.lat)).collect(),
            _ => couplets
                .iter()
                .map(|h| Detection::with_strength(h.lon, h.lat, h.vrot_ms as f64 * 1.943_844))
                .collect(),
        };
        let place = crate::rules::place_label(&rule.place, &settings);
        match hits
            .iter()
            .find(|h| crate::rules::matches(rule, h, &settings))
        {
            Some(h) => {
                let strength = h.strength.map(|v| format!(" ({v:.0})")).unwrap_or_default();
                println!(
                    "  {label}: FIRES at {:.3},{:.3}{strength} — {place}",
                    h.lat, h.lon
                );
            }
            // Say which of the two reasons it was: nothing detected at all, or nothing that got
            // past the threshold and the place.
            None if hits.is_empty() => println!("  {label}: quiet (nothing detected)"),
            None => println!(
                "  {label}: quiet ({} detections, none past the threshold at {place})",
                hits.len()
            ),
        }
    }
    Ok(())
}

/// Rotation verify: download the latest volume, bin the dealiased velocity at the lowest tilt,
/// run the couplet detector, and print any hits. Proves the detection pipeline on real data.
pub fn run_rotation(site: &str) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let vel = rt.block_on(async {
        let scan = level2::download_latest_scan(site, chrono::Utc::now().date_naive()).await?;
        level2::bin_scan_opts(&scan, Moment::Velocity, 0, true)
    })?;
    println!(
        "{site}: V {}x{} @ {:.2}°",
        vel.az_bins, vel.gate_count, vel.elevation_deg
    );
    let hits = wxdata::rotation::detect(&vel, 25.0, 15.0, 150.0, 3);
    println!(
        "rotation couplets (>=25 m/s gate-to-gate, 15-150 km, >=3 gates): {}",
        hits.len()
    );
    for h in hits.iter().take(8) {
        println!(
            "  {:.3},{:.3}  vrot {:.0} kt  g2g {:.0} m/s  {:.0} km  {} gates",
            h.lat,
            h.lon,
            h.vrot_ms * 1.943_844,
            h.g2g_ms,
            h.range_km,
            h.gates
        );
    }
    Ok(())
}

/// Fetch the VAD wind profile for a site and print the levels (altitude, dir/speed, u/v).
pub fn run_vwp(site: &str) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let levels = rt.block_on(async {
        let http = reqwest::Client::new();
        wxdata::level3::fetch_vwp(&http, site).await
    });
    println!("{site}: {} VAD levels", levels.len());
    for l in &levels {
        println!(
            "  {:>5.1} kft  {:>3.0}° {:>3.0} kt   u {:>6.1} v {:>6.1} m/s  rms {:.1}",
            l.alt_kft, l.dir_deg, l.speed_kt, l.u_ms, l.v_ms, l.rms_kt
        );
    }
    Ok(())
}

/// Wait for the first live chunk-stream update for `site` and render it to a PNG.
///
/// Verifies the full chunks -> assemble -> merge -> bin -> render path windowless.
pub fn run_live(out_path: &str, site: &str, moment: Moment) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    let sweep = rt.block_on(async {
        // Seed with the SECOND-newest archived volume so the in-progress live volume the
        // stream joins genuinely differs (an up-to-date base would correctly yield no update).
        let day = chrono::Utc::now().date_naive();
        let mut ids = level2::list_volumes(site, day).await?;
        let seed = ids.pop().and_then(|_| ids.pop()).or_else(|| ids.pop());
        let base = match seed {
            Some(id) => level2::download_scan(id, None).await?,
            None => level2::download_latest_scan(site, day).await?,
        };
        println!("base volume: {} sweeps", base.sweeps().len());
        let base = std::sync::Arc::new(base);

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let site_owned = site.to_string();
        let handle = tokio::spawn(async move {
            let _ = wxdata::live::PUBLIC_PROVIDER.stream(
                site_owned,
                base,
                || true,
                move |u| {
                    let _ = tx.send(u);
                },
            )
            .await;
        });

        // First update should arrive within a couple minutes (backfill emits immediately).
        let update = tokio::time::timeout(std::time::Duration::from_secs(180), rx.recv())
            .await
            .map_err(|_| anyhow::anyhow!("no live update within 180s"))?
            .ok_or_else(|| anyhow::anyhow!("stream closed before first update"))?;
        handle.abort();
        println!(
            "live update: {} ({} sweeps, {} changed tilts)",
            update.name,
            update.scan.sweeps().len(),
            update.changed.len()
        );
        level2::bin_scan(&update.scan, moment, 0)
    })?;

    println!(
        "sweep: {} {:.2}deg {}x{}",
        site, sweep.elevation_deg, sweep.gate_count, sweep.az_bins
    );
    let camera = Camera::at_lonlat(sweep.radar_lon as f64, sweep.radar_lat as f64, 7.0);
    let (center, scale) = camera.world_to_clip_uniform((size() as f32, size() as f32));
    let table = crate::colormap::default_table(moment).clone();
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
    render_to_png(&rt, cb, out_path)
}
