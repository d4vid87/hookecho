//! Headless verify harness: render the radar or overlay layers to a PNG with no window.
//!
//! `--headless <out.png> [SITE] [--moment M] [--tilt N]` renders one real radar sweep.
//! `--headless-overlay <out.png>` fetches live NWS alerts + SPC Day 1 outlook and renders
//! the vector overlay over CONUS. Both use the exact pipelines the GUI uses.

mod fields;
mod gpu;
mod overlays;
mod radar;
mod reports;
mod volume;

#[cfg(test)]
mod golden_tests;

pub use fields::{
    run_diff, run_env, run_field, run_global, run_hrrr, run_hrrr_layer, run_l3grid, run_mrms,
};
pub use overlays::{run_lightning, run_overlay, run_placefile};
pub use radar::{
    run_cells, run_dualpol, run_live, run_mosaic, run_multipane, run_rotation, run_rules,
    run_tds, run_vwp,
};
pub use reports::{
    parse_hhmm, run_afd, run_alerts, run_archwarn, run_aviation, run_chasepack, run_climatology,
    run_contours, run_gauges, run_indices, run_metar, run_obs, run_outlooks, run_probsevere,
    run_reports, run_spotters, run_tropical, run_verify,
};
pub use volume::{run_3d, run_cappi, run_xsection};

#[cfg(test)]
pub(crate) use gpu::{new_target, read_target};
use crate::overlay_build;
use crate::render::{mercator::Camera, MapCallback, OverlayUpload};
use crate::tiles::{BasemapStyle, TileManager};
use gpu::render_to_png_stamped;
use wxdata::level2::{self, Moment};

/// Output edge length in pixels, and the zoom override, if either was asked for.
///
/// Process-global rather than threaded through the dozen render entry points, because every
/// caller of those is already serialized: the CLI renders once and exits, and the server holds a
/// render mutex for the whole call. Set it inside that lock or not at all.
static WIDTH_PX: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1000);
static HEIGHT_PX: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1000);
/// The zoom override as `f64` bits, or `u64::MAX` for "no override" — no float is that pattern.
static ZOOM_OVERRIDE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);

/// Edge length of the rendered PNG. Square: every camera the harness builds is square, and a
/// non-square viewport would need the world-to-clip uniform to carry an aspect ratio it doesn't.
fn size() -> u32 {
    WIDTH_PX.load(std::sync::atomic::Ordering::Relaxed)
}

fn dimensions() -> (u32, u32) {
    (
        WIDTH_PX.load(std::sync::atomic::Ordering::Relaxed),
        HEIGHT_PX.load(std::sync::atomic::Ordering::Relaxed),
    )
}

/// Whether the renders that follow carry warning polygons, a caption, a color bar and city
/// labels. Off for the CLI verifiers and the golden tests, which want the bare pipeline; on for
/// the server, whose renders are shared as pictures and have to say what they are.
///
/// Process-global for the same reason as the two knobs above, and set under the same lock.
static EXTRAS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TRANSPARENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Ask for warnings + chrome (or not) on the renders that follow.
pub fn set_extras(on: bool) {
    EXTRAS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Clear headless PNG output to alpha zero. Opaque basemap tiles remain opaque when requested.
pub fn set_transparent(on: bool) {
    TRANSPARENT.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn clear_color() -> wgpu::Color {
    background_clear(TRANSPARENT.load(std::sync::atomic::Ordering::Relaxed))
}

fn background_clear(transparent: bool) -> wgpu::Color {
    wgpu::Color {
        r: 0.05,
        g: 0.05,
        b: 0.08,
        a: if transparent { 0.0 } else { 1.0 },
    }
}

fn extras() -> bool {
    EXTRAS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Ask for different output dimensions (256..=4096 px per edge) and/or zoom.
///
/// `px: None` leaves the size where it was, but **`zoom: None` clears the override** rather than
/// leaving it: the caller is saying "frame this the way the site deserves", and on a server the
/// previous caller was somebody else's request. The national mosaic asks for a continental zoom
/// every four minutes, and a sticky override handed that framing to every site snapshot after it
/// — a radar page showing the whole continent with a `KFWS · REF 0.5°` caption on it.
pub fn set_output(px: Option<(u32, u32)>, zoom: Option<f64>) {
    if let Some((width, height)) = px {
        let (width, height) = clamp_dimensions(width, height);
        WIDTH_PX.store(width, std::sync::atomic::Ordering::Relaxed);
        HEIGHT_PX.store(height, std::sync::atomic::Ordering::Relaxed);
    }
    ZOOM_OVERRIDE.store(
        zoom.map_or(u64::MAX, |z| z.clamp(1.0, 14.0).to_bits()),
        std::sync::atomic::Ordering::Relaxed,
    );
}

fn clamp_dimensions(width: u32, height: u32) -> (u32, u32) {
    (width.clamp(256, 4096), height.clamp(256, 4096))
}

/// Built-in alternate palette for the renders that follow, or `None` for each moment's default.
///
/// Same process-global shape as [`set_output`], and set under the same render lock — and for the
/// same reason it clears rather than persists: the next render is somebody else's request, and a
/// sticky palette would hand one caller's colorblind-safe table to every snapshot after it.
static PALETTE_NAME: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Ask for a built-in alternate palette (by its [`crate::colormap::alt_names`] name) on the
/// renders that follow. `None` restores the moment's default table.
pub fn set_palette(name: Option<String>) {
    if let Ok(mut p) = PALETTE_NAME.lock() {
        *p = name;
    }
}

/// `HOOKECHO_CAM=lon,lat,zoom` overrides any headless camera — framing knob for screenshots.
/// An explicit `--zoom`/`?zoom=` beats both, since it was typed for this render.
fn cam_or_env(lon: f64, lat: f64, zoom: f64) -> Camera {
    let asked = ZOOM_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed);
    let asked = (asked != u64::MAX).then(|| f64::from_bits(asked));
    if let Ok(v) = std::env::var("HOOKECHO_CAM") {
        let p: Vec<f64> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
        if p.len() == 3 {
            return Camera::at_lonlat(p[0], p[1], asked.unwrap_or(p[2]));
        }
    }
    Camera::at_lonlat(lon, lat, asked.unwrap_or(zoom))
}

/// Raster tiles, vector tiles and the place names that came with them.
type Basemap = (
    Vec<crate::render::PendingTile>,
    Vec<crate::render::VisibleTile>,
    Vec<crate::render::PendingVectorTile>,
    Vec<crate::render::VisibleTile>,
    Vec<crate::vector_tiles::PlaceLabel>,
);

/// Basemap for the national-layer renders, so field mosaics sit over a real map instead of
/// the bare clear color. Default: dark vector tiles (same fetch path as `run`).
/// `HOOKECHO_BASEMAP=<slug>` switches styles, e.g. `mapbox-satellite-streets` or `opera-radar`
/// (provider keys come from the saved Settings — never logged).
fn national_basemap(rt: &tokio::runtime::Runtime, camera: &Camera) -> Basemap {
    let vp = (size() as f32, size() as f32);
    let client = reqwest::Client::new();
    let style = std::env::var("HOOKECHO_BASEMAP")
        .map(|slug| BasemapStyle::from_slug(&slug)).unwrap_or(BasemapStyle::Dark).resolve(true);
    let (mut raster, raster_visible) = if style.is_raster() {
        let settings = crate::settings::Settings::load();
        let tm = TileManager::new(crate::rt::Spawner::new(rt.handle().clone()));
        let vis = tm.visible(style, camera, vp, 0.0);
        let tiles = rt.block_on(crate::tiles::fetch_visible(
            &client, style, &vis, &settings.mapbox_key, &settings.maptiler_key,
        ));
        println!("basemap {}: {} raster tiles", style.label(), tiles.len());
        (tiles, vis)
    } else { (Vec::new(), Vec::new()) };
    // National export callbacks share the one-shot basemap slot 0; match that upload identity.
    for tile in &mut raster { tile.style = 0; }
    let Some(palette) = style.vector_palette() else {
        return (raster, raster_visible, Vec::new(), Vec::new(), Vec::new());
    };
    let vis = crate::tiles::tile_cover(camera, vp, 14, 0.0);
    let tiles = rt.block_on(async {
        let template = crate::vector_tiles::fetch_tilejson(&client, None).await?;
        Some(
            crate::vector_tiles::fetch_visible_vector(
                &client,
                &template,
                palette,
                camera.zoom,
                &vis,
            )
            .await,
        )
    });
    match tiles {
        Some((t, labels)) => {
            println!("basemap: {} vector tiles", t.len());
            (
                raster,
                raster_visible,
                t,
                vis,
                labels,
            )
        }
        None => (raster, raster_visible, Vec::new(), Vec::new(), Vec::new()),
    }
}

/// The active warning polygons, tessellated for the overlay layer — or `None` when nothing is
/// warned and there is nothing to draw.
///
/// Only the three polygon warnings the app leads with: watches and advisories are county-sized
/// wash that hides the radar underneath, which is the thing the picture is of.
fn warnings_overlay(
    rt: &tokio::runtime::Runtime,
    client: &reqwest::Client,
    zoom: f64,
) -> Option<OverlayUpload> {
    let warned = cached_warnings(rt, client)?;
    if warned.is_empty() {
        return None;
    }
    let geom = overlay_build::build(&warned, zoom);
    Some(OverlayUpload {
        vertices: geom.vertices,
        indices: geom.indices,
    })
}

/// How long one alerts fetch serves every render that follows. A server rendering a wall of
/// sites otherwise asks api.weather.gov once per picture for a feed that changes once a minute.
const WARNING_TTL: std::time::Duration = std::time::Duration::from_secs(60);

/// The lead warnings, from cache when they are fresh enough. `None` means "nothing to draw",
/// whether that is because nothing is warned or because the feed could not be reached — a picture
/// with no warnings on it is worth more than no picture.
fn cached_warnings(
    rt: &tokio::runtime::Runtime,
    client: &reqwest::Client,
) -> Option<Vec<wxdata::overlay::GeoFeature>> {
    static CACHE: std::sync::Mutex<Option<(std::time::Instant, Vec<wxdata::overlay::GeoFeature>)>> =
        std::sync::Mutex::new(None);
    let mut slot = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, warned)) = slot.as_ref() {
        if at.elapsed() < WARNING_TTL {
            return (!warned.is_empty()).then(|| warned.clone());
        }
    }
    let warned = match rt.block_on(wxdata::alerts::fetch_polygon_alerts(client)) {
        Ok(f) => f.into_iter().filter(is_lead_warning).collect::<Vec<_>>(),
        Err(e) => {
            log::warn!("alerts for render unavailable: {e}");
            return None;
        }
    };
    *slot = Some((std::time::Instant::now(), warned.clone()));
    (!warned.is_empty()).then_some(warned)
}

/// Tornado, severe thunderstorm and flash flood warnings — the three the app's overlay leads with.
fn is_lead_warning(f: &wxdata::overlay::GeoFeature) -> bool {
    f.kind == wxdata::overlay::FeatureKind::Warning
        && matches!(
            f.title.as_str(),
            "Tornado Warning" | "Severe Thunderstorm Warning" | "Flash Flood Warning"
        )
}

/// The one line under the picture: what radar, what product, what tilt, when, and whose render.
fn caption(site: &str, moment: Moment, elevation_deg: f32, at: Option<&str>) -> String {
    let when = at.unwrap_or("latest");
    format!(
        "{site} · {} {elevation_deg:.1}° · {when} · hookecho.io",
        moment.short_name()
    )
}

/// City names, projected to pixels, biggest places first so the collision pass keeps those.
fn screen_labels(
    labels: &[crate::vector_tiles::PlaceLabel],
    camera: &Camera,
    vp: (f32, f32),
) -> Vec<(f32, f32, String)> {
    let mut cities: Vec<_> = labels.iter().filter(|l| l.city).collect();
    cities.sort_by_key(|l| l.rank);
    // One name, one label. A place sits in every tile that overlaps it, and a frame covers
    // dozens of tiles, so the same city arrives many times over — and since they are all at the
    // same pixel, the copies collided with each other and ate the budget. Dallas, Houston and
    // Oklahoma City were the only names surviving on a frame that had five thousand labels to
    // choose from.
    let mut seen = std::collections::HashSet::new();
    cities.retain(|l| seen.insert(l.name.clone()));
    cities
        .iter()
        .map(|l| {
            let (x, y) = camera.world_to_screen((l.world[0], l.world[1]), vp);
            (x, y, l.name.clone())
        })
        .filter(|(x, y, _)| *x > 0.0 && *y > 0.0 && *x < vp.0 && *y < vp.1)
        .take(25)
        .collect()
}

/// A volume time as it appears in a caption: `2026-08-29 20:32Z`, always UTC.
fn stamp_time(t: &chrono::DateTime<chrono::Utc>) -> String {
    t.format("%Y-%m-%d %H:%MZ").to_string()
}

/// A deliberate archive request cannot borrow yesterday's live-loop tail or ignore bad time input.
fn select_archive_frame(
    frames: Vec<level2::Identifier>, day: chrono::NaiveDate, hhmm: Option<&str>,
) -> anyhow::Result<level2::Identifier> {
    let target_min = hhmm.map(|value| parse_hhmm(value)
        .ok_or_else(|| anyhow::anyhow!("invalid UTC time {value}; expected HH:MM"))).transpose()?;
    let frames = frames.into_iter().filter(|frame|
        frame.date_time().is_some_and(|at| at.date_naive() == day));
    let frame = if let Some(target_min) = target_min {
        frames.min_by_key(|frame| {
            let time = frame.date_time().expect("filtered dated frame").time();
            (time.signed_duration_since(chrono::NaiveTime::MIN).num_minutes() - target_min).abs()
        })
    } else {
        frames.max_by_key(level2::Identifier::date_time)
    };
    frame.ok_or_else(|| anyhow::anyhow!("no published radar volumes for {day}; the selected source may only retain recent scans"))
}

/// Render one real radar sweep for `site` to a PNG.
///
/// `pal` optionally overrides the moment's colormap with a GRLevelX `.pal` file (verifies the
/// custom color-table path end to end).
#[allow(clippy::too_many_arguments)]
pub fn run(
    out_path: &str,
    site: &str,
    moment: Moment,
    tilt: usize,
    smooth: bool,
    pal: Option<&str>,
    storm_uv: Option<(f32, f32)>,
    date: Option<chrono::NaiveDate>,
    hhmm: Option<&str>,
    basemap: BasemapStyle,
    dealias: bool,
) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    // A `.pal` file on the command line beats everything: it is the caller holding the table in
    // their hand. Otherwise an alternate may have been requested by name — never by path, so a
    // request can never name a file.
    let table = match pal {
        Some(path) => crate::colormap::parse_pal(&std::fs::read_to_string(path)?)?,
        None => PALETTE_NAME
            .lock()
            .ok()
            .and_then(|p| p.as_deref().and_then(|name| crate::colormap::builtin_alt(moment, name)))
            .unwrap_or_else(|| crate::colormap::default_table(moment).clone()),
    };

    // The volume's own time, formatted, for the caption — carried as a string because each
    // network hands back a different chrono type for it and the caption is all any of them feed.
    let (sweep, scan_time) = rt.block_on(async {
        let http = reqwest::Client::builder()
            .user_agent(wxdata::alerts::USER_AGENT)
            .build()?;
        let network = wxdata::sites::network(site);
        // A requested time must use timestamped objects, including the rolling European caches.
        if let Some(day) = date.or_else(|| hhmm.map(|_| chrono::Utc::now().date_naive())) {
            use wxdata::sites::Network;
            let frames = match network {
                Network::Nexrad => level2::list_volumes(site, day).await?,
                Network::Tdwr => wxdata::tdwr::list_volumes(&http, site, day).await?,
                Network::Dwd => wxdata::dwd::list_volumes(&http, site, day).await?,
                Network::Opera => wxdata::opera::list_volumes(&http, site, day).await?,
            };
            let id = select_archive_frame(frames, day, hhmm)?;
            eprintln!("archive frame: {}", id.name());
            let requested_time = id.date_time().expect("selected dated frame");
            let (time, scan) = match network {
                Network::Nexrad => (requested_time, level2::download_scan(id, None).await?),
                Network::Tdwr => wxdata::tdwr::fetch_volume_at(&http, &id).await.map(|(_, time, scan)| (time, scan))?,
                Network::Dwd => wxdata::dwd::fetch_volume_at(&http, &id).await.map(|(_, time, scan)| (time, scan))?,
                Network::Opera => wxdata::opera::fetch_volume_at(&http, &id).await.map(|(_, time, scan)| (time, scan))?,
            };
            return Ok((level2::bin_scan_opts(&scan, moment, tilt, dealias)?, Some(stamp_time(&time))));
        }
        // The live path assembles the newest published volume with the same binner as Level II.
        if network != wxdata::sites::Network::Nexrad {
            let fetched = match network {
                wxdata::sites::Network::Tdwr => wxdata::tdwr::fetch_volume(&http, site, None, None).await
                    .map(|result| result.map(|(name, time, scan, _)| (name, time, scan))),
                wxdata::sites::Network::Dwd => wxdata::dwd::fetch_volume(&http, site, None).await,
                wxdata::sites::Network::Opera => wxdata::opera::fetch_volume(&http, site, None).await,
                wxdata::sites::Network::Nexrad => unreachable!("guarded above"),
            }?;
            let (name, time, scan) =
                fetched.ok_or_else(|| anyhow::anyhow!("no current volume for {site}"))?;
            eprintln!("live volume: {name}");
            return Ok((
                level2::bin_scan_opts(&scan, moment, tilt, dealias)?,
                Some(stamp_time(&time)),
            ));
        }
        let mut day = chrono::Utc::now().date_naive();
        for _ in 0..3 {
            // `download_latest_scan` throws the volume identifier away, and the identifier is
            // where the volume's time lives — so the same two calls are made here by hand.
            let latest = level2::list_volumes(site, day)
                .await
                .map(|mut v| v.pop())
                .unwrap_or_default();
            match latest {
                Some(id) => {
                    let at = id.date_time().map(|t| stamp_time(&t));
                    let scan = level2::download_scan(id, None).await?;
                    return Ok((level2::bin_scan_opts(&scan, moment, tilt, dealias)?, at));
                }
                None => {
                    eprintln!("{day}: no volumes");
                    day = day.pred_opt().unwrap();
                }
            }
        }
        anyhow::bail!("no volumes for {site} in last 3 days")
    })?;
    let echo_gates = sweep.data.iter().filter(|&&v| v > 1).count();
    println!(
        "sweep: {} {:.2}deg {}x{} grid, {} echo gates, radar {:.3},{:.3}",
        site,
        sweep.elevation_deg,
        sweep.gate_count,
        sweep.az_bins,
        echo_gates,
        sweep.radar_lat,
        sweep.radar_lon
    );

    let camera = cam_or_env(sweep.radar_lon as f64, sweep.radar_lat as f64, 7.0);
    let (width, height) = dimensions();
    let vp = (width as f32, height as f32);
    let (center, scale) = camera.world_to_clip_uniform(vp);
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (compatible; hookecho/0.0; +github.com/d4vid87/hookecho)")
        .build()?;

    // Transparent weather rasters also need their vector basemap beneath the observed coverage.
    // Provider keys come from the saved Settings (never logged).
    let settings = crate::settings::Settings::load();
    let (new_tiles, visible) = if basemap.is_raster() {
        let tm = TileManager::new(crate::rt::Spawner::new(rt.handle().clone()));
        // Style is passed per call so the zoom cap matches this source (GOES layers top out early).
        let vis = tm.visible(basemap, &camera, vp, 0.0);
        let tiles = rt.block_on(crate::tiles::fetch_visible(
            &client,
            basemap,
            &vis,
            &settings.mapbox_key,
            &settings.maptiler_key,
        ));
        println!("basemap {}: {} tiles fetched", basemap.label(), tiles.len());
        (tiles, vis)
    } else {
        (Vec::new(), Vec::new())
    };
    let mut place_labels: Vec<crate::vector_tiles::PlaceLabel> = Vec::new();
    let (new_vector_tiles, visible_vector) = if let Some(palette) = basemap.vector_palette() {
        let tess_zoom = camera.zoom;
        let vis = crate::tiles::tile_cover(&camera, vp, 14, 0.0);
        let (tiles, labels) = rt.block_on(async {
            let template = crate::vector_tiles::fetch_tilejson(&client, None)
                .await
                .ok_or_else(|| anyhow::anyhow!("no tilejson template"))?;
            println!("tilejson template: {template}");
            Ok::<_, anyhow::Error>(
                crate::vector_tiles::fetch_visible_vector(
                    &client,
                    &template,
                    palette,
                    tess_zoom,
                    &vis,
                )
                .await,
            )
        })?;
        let verts: usize = tiles.iter().map(|t| t.vertices.len()).sum();
        println!(
            "vector basemap {}: {} tiles, {} verts, {} labels",
            basemap.label(),
            tiles.len(),
            verts,
            labels.len()
        );
        for l in labels.iter().take(8) {
            println!("  label: {} (rank {}, city {})", l.name, l.rank, l.city);
        }
        place_labels = labels;
        (tiles, vis)
    } else {
        (Vec::new(), Vec::new())
    };

    // Warnings and chrome, when the caller asked for them (the server does; the verifiers do not).
    let overlay = extras()
        .then(|| warnings_overlay(&rt, &client, camera.zoom))
        .flatten();
    let stamp = extras().then(|| crate::chrome::Stamp {
        caption: caption(site, moment, sweep.elevation_deg, scan_time.as_deref()),
        bar: Some(crate::chrome::Bar {
            table: table.clone(),
            unit: moment.units(),
        }),
        labels: screen_labels(&place_labels, &camera, vp),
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
        new_tiles,
        visible,
        basemap_key: u64::from(basemap.key()),
        vector_over_raster: false,
        radar_upload: Some(crate::app::to_upload(
            &sweep, &table, None, smooth, storm_uv, None, false,
        )),
        radar_relief: 1.0,
        radar_surface: false,
        draw_radar: true,
        draw_overlay: overlay.is_some(),
        warning_overlay: None, alert_opacity: 1.0,
        overlay_upload: overlay,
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
    render_to_png_stamped(&rt, cb, out_path, stamp.as_ref())
}
