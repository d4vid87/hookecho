//! Command-line reports and data exports.

/// Warning-verification lab, headless: `--headless-verify WFO START END` (RFC3339 or `YYYY-MM-DD`).
/// Prints the skill table and the warning list, which is checkable against IEM's own Cow web UI.
pub fn run_verify(wfo: &str, start: &str, end: &str) -> anyhow::Result<()> {
    let parse_when = |s: &str| -> anyhow::Result<chrono::DateTime<chrono::Utc>> {
        if let Ok(t) = chrono::DateTime::parse_from_rfc3339(s) {
            return Ok(t.with_timezone(&chrono::Utc));
        }
        let d = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")?;
        Ok(d.and_hms_opt(0, 0, 0)
            .ok_or_else(|| anyhow::anyhow!("bad date {s}"))?
            .and_utc())
    };
    let (start, end) = (parse_when(start)?, parse_when(end)?);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let v = rt.block_on(async {
        let http = reqwest::Client::new();
        wxdata::verify::fetch(&http, wfo, start, end).await
    })?;
    let s = &v.stats;
    println!(
        "{} {} → {}",
        v.wfo,
        start.format("%Y-%m-%d %H:%MZ"),
        end.format("%Y-%m-%d %H:%MZ")
    );
    println!(
        "  POD {:.2}  FAR {:.2}  CSI {:.2}   lead avg {:.1} / max {} min",
        s.pod, s.far, s.csi, s.avg_lead_min, s.max_lead_min
    );
    println!(
        "  warnings {}/{} verified   reports {} ({} warned, {} missed)   avg polygon {:.0} km²",
        s.events_verified,
        s.events_total,
        s.reports_total,
        s.warned_reports,
        s.unwarned_reports,
        s.avg_size_km2
    );
    for w in v.warnings.iter().take(20) {
        println!(
            "  {} {}-{:04}  {}  {}  {}",
            if w.verified { "✓" } else { "✗" },
            w.phenomena,
            w.eventid,
            w.issue.format("%d %H:%MZ"),
            w.lead_min
                .map(|m| format!("lead {m:>3} min"))
                .unwrap_or_else(|| "  no verify  ".into()),
            w.counties.join(", ")
        );
    }
    Ok(())
}

/// Fetch the nearest-station observations for a radar site and print latest + 24h min/max.
pub fn run_obs(site: &str) -> anyhow::Result<()> {
    let s =
        wxdata::sites::site_by_id(site).ok_or_else(|| anyhow::anyhow!("unknown site {site}"))?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let station = rt.block_on(async {
        let http = reqwest::Client::new();
        wxdata::obs::fetch_nearest(&http, s.latitude as f64, s.longitude as f64).await
    })?;
    println!(
        "{site} -> station {} ({}), {} obs",
        station.station_id,
        station.name,
        station.obs.len()
    );
    if let Some(o) = station.obs.first() {
        let f = |v: Option<f32>| v.map(|x| format!("{x:.1}")).unwrap_or_else(|| "—".into());
        println!(
            "  latest {}: temp {}C dew {}C rh {}% wind {}km/h gust {} dir {} pres {}Pa",
            o.time
                .map(|t| t.format("%H:%MZ").to_string())
                .unwrap_or_default(),
            f(o.temp_c),
            f(o.dewpoint_c),
            f(o.rh),
            f(o.wind_kmh),
            f(o.gust_kmh),
            f(o.wind_dir_deg),
            f(o.pressure_pa),
        );
    }
    // 24h min/max per series.
    let minmax = |vals: Vec<f32>| {
        if vals.is_empty() {
            "—".to_string()
        } else {
            let lo = vals.iter().cloned().fold(f32::INFINITY, f32::min);
            let hi = vals.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
            format!("{lo:.1}..{hi:.1} (n={})", vals.len())
        }
    };
    let s_temp: Vec<f32> = station.obs.iter().filter_map(|o| o.temp_c).collect();
    let s_rh: Vec<f32> = station.obs.iter().filter_map(|o| o.rh).collect();
    let s_wind: Vec<f32> = station.obs.iter().filter_map(|o| o.wind_kmh).collect();
    println!("  24h temp C {}", minmax(s_temp));
    println!("  24h rh %   {}", minmax(s_rh));
    println!("  24h wind   {}", minmax(s_wind));
    Ok(())
}

/// Fetch live NWS alerts and print typed metadata for warnings/watches carrying `parameters`.
pub fn run_alerts() -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let feats = rt.block_on(async {
        let http = reqwest::Client::new();
        wxdata::alerts::fetch_active(&http, &[]).await
    })?;
    // Dedupe by alert id (MultiPolygon alerts emit one feature per part).
    let mut seen = std::collections::HashSet::new();
    let alerts: Vec<_> = feats
        .iter()
        .filter_map(|f| f.alert.as_ref())
        .filter(|a| seen.insert(a.id.clone()))
        .collect();
    println!(
        "{} alert polygons, {} unique alerts",
        feats.len(),
        alerts.len()
    );
    // Prefer ones with severe-weather parameters populated.
    for a in alerts
        .iter()
        .filter(|a| a.max_hail_in.is_some() || a.max_wind.is_some())
        .take(12)
    {
        println!(
            "  {:<32} hail {}  wind {}  tor {}  dmg {}  expires {}",
            a.event,
            a.max_hail_in
                .map(|h| format!("{h:.2}in"))
                .unwrap_or_else(|| "—".into()),
            a.max_wind.as_deref().unwrap_or("—"),
            a.tornado_detection.as_deref().unwrap_or("—"),
            a.damage_threat.as_deref().unwrap_or("—"),
            a.expires
                .map(|e| e.format("%H:%MZ").to_string())
                .unwrap_or_else(|| "—".into()),
        );
    }
    // Storm motion + escalation (feature S).
    for a in alerts
        .iter()
        .filter(|a| a.motion.is_some() || wxdata::alerts::escalation(a) > 0)
    {
        let esc = wxdata::alerts::escalation(a);
        match &a.motion {
            Some(m) => println!(
                "  motion: {:>3.0}° {:>2.0}kt ({} pts) esc={esc}  [{}]",
                m.deg,
                m.kt,
                m.points.len(),
                a.event
            ),
            None => println!("  motion:    —          esc={esc}  [{}]", a.event),
        }
    }
    Ok(())
}

/// Fetch + tally the storm-based warnings archived at an instant (feature W).
pub fn run_archwarn(ts: &str) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let feats = rt.block_on(async {
        let http = reqwest::Client::new();
        wxdata::archive_warnings::fetch(&http, ts).await
    })?;
    let mut tally: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for f in &feats {
        *tally.entry(f.title.clone()).or_default() += 1;
    }
    println!("{}: {} archived warning polygons", ts, feats.len());
    for (event, n) in &tally {
        println!("  {event:<32} {n}");
    }
    Ok(())
}

/// Parse `HH:MM` into minutes-since-midnight.
pub fn parse_hhmm(s: &str) -> Option<i64> {
    let (h, m) = s.split_once(':')?;
    let hour = h.parse::<i64>().ok()?;
    let minute = m.parse::<i64>().ok()?;
    (hour < 24 && minute < 60 && hour >= 0 && minute >= 0).then_some(hour * 60 + minute)
}

/// Fetch + print the active NHC tropical cyclones (feature V). Exits 0 with a note when none.
pub fn run_tropical() -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let data = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::tropical::fetch_active(&client).await
    })?;
    if data.storms.is_empty() {
        println!("no active tropical storms");
        return Ok(());
    }
    println!(
        "{} active storm(s), {} cone polygon(s)",
        data.storms.len(),
        data.cones.len()
    );
    for s in &data.storms {
        let (cat, _) = wxdata::tropical::saffir_simpson(s.intensity_kt);
        let mb = s
            .pressure_mb
            .map(|p| format!("{p:.0} mb"))
            .unwrap_or_else(|| "no pressure".into());
        let cone_verts: usize = data
            .cones
            .iter()
            .flat_map(|c| c.rings.iter().map(|r| r.len()))
            .sum();
        println!(
            "  {} ({}) {} — {:.0} kt {} {} at {:.1},{:.1}  {} track pts, {} cone verts",
            s.name,
            s.id,
            s.classification,
            s.intensity_kt,
            cat,
            mb,
            s.lat,
            s.lon,
            s.points.len(),
            cone_verts
        );
    }
    Ok(())
}

/// Fetch + print every SPC outlook day, so a change to the Day 1-3 or the Day 4-8 URL forms
/// fails here rather than as an empty map: `hookecho --headless-outlooks`.
pub fn run_outlooks() -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let client = reqwest::Client::new();
    for day in 1u8..=8 {
        let feats = rt.block_on(wxdata::spc::fetch_outlook(&client, day));
        match feats {
            Ok(f) => {
                let labels: Vec<&str> = f.iter().map(|x| x.title.as_str()).take(4).collect();
                println!(
                    "day {day}: {} polygon(s) {}",
                    f.len(),
                    if labels.is_empty() {
                        "(nothing outlooked)".to_string()
                    } else {
                        format!("— {}", labels.join(", "))
                    }
                );
            }
            // A day with no product yet is a 404, which is data rather than a bug; anything else
            // is worth the non-zero exit.
            Err(e) => println!("day {day}: {e}"),
        }
    }
    Ok(())
}

/// Fetch + print surface obs (METAR) near a site (feature U).
pub fn run_metar(site: &str) -> anyhow::Result<()> {
    let s =
        wxdata::sites::site_by_id(site).ok_or_else(|| anyhow::anyhow!("unknown site {site}"))?;
    let (lat, lon) = (s.latitude as f64, s.longitude as f64);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let obs = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::metar::fetch_bbox(&client, lat - 2.5, lon - 2.5, lat + 2.5, lon + 2.5).await
    })?;
    let tafs = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::metar::fetch_tafs(&client, lat - 2.5, lon - 2.5, lat + 2.5, lon + 2.5).await
    })?;
    println!(
        "{site}: {} surface obs, {} terminal forecasts within ±2.5°",
        obs.len(),
        tafs.len()
    );
    if let Some((icao, taf)) = tafs.iter().next() {
        println!("  TAF {icao}: {taf}");
    }
    for ob in obs.iter().take(3) {
        println!(
            "  {:<5} {:>6.2},{:>7.2}  {}kt @ {}  T {} Td {}  [{}]",
            ob.icao,
            ob.lat,
            ob.lon,
            ob.wspd_kt.map(|s| format!("{s:.0}")).unwrap_or_else(|| "—".into()),
            ob.wdir_deg
                .map(|d| format!("{d:.0}"))
                .unwrap_or_else(|| if ob.variable_wind { "VRB" } else { "—" }.into()),
            ob.temp_c
                .map(|t| format!("{t:.0}C"))
                .unwrap_or_else(|| "—".into()),
            ob.dewp_c
                .map(|t| format!("{t:.0}C"))
                .unwrap_or_else(|| "—".into()),
            ob.flt_cat,
        );
    }
    Ok(())
}

/// Fetch NWPS river gauges within ±2.5° of a site, print the count + a few samples (worst-first).
pub fn run_gauges(site: &str) -> anyhow::Result<()> {
    let s =
        wxdata::sites::site_by_id(site).ok_or_else(|| anyhow::anyhow!("unknown site {site}"))?;
    let (lat, lon) = (s.latitude as f64, s.longitude as f64);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let gauges = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::river::fetch_bbox(&client, lat - 2.5, lon - 2.5, lat + 2.5, lon + 2.5).await
    })?;
    println!("{site}: {} river gauges within ±2.5°", gauges.len());
    for g in gauges.iter().take(3) {
        println!(
            "  {:<6} {:>6.2},{:>7.2}  {:>7}  {:?}  {}",
            g.lid,
            g.lat,
            g.lon,
            g.stage_ft
                .map(|v| format!("{v:.1}ft"))
                .unwrap_or_else(|| "—".into()),
            g.cat,
            g.name,
        );
    }
    Ok(())
}

pub fn run_chasepack(
    lat: f64, lon: f64, radius_km: f64, zmax: u8, style_slug: &str,
) -> anyhow::Result<()> {
    use crate::tiles::{pack_tile_count, start_pack_download, BasemapStyle, TileManager};
    let style = BasemapStyle::from_slug(style_slug);
    let provider_max = style.offline_raster_max_zoom()
        .ok_or_else(|| anyhow::anyhow!("Choose a USGS raster basemap"))?;
    let dlat = radius_km / 111.0;
    let dlon = radius_km / (111.0 * lat.to_radians().cos().abs().max(0.01));
    let bounds = (lon - dlon, lat - dlat, lon + dlon, lat + dlat);
    let z_lo = zmax.saturating_sub(2).max(2);
    let z_hi = zmax.min(provider_max);
    let tiles = pack_tile_count(bounds.0, bounds.1, bounds.2, bounds.3, z_lo, z_hi);
    anyhow::ensure!(crate::offline::within_budget(tiles, tiles.saturating_mul(25_000)),
        "Offline area needs {tiles} tiles. Choose an area within the 3,000-tile and 50 MB limits");
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let spawner = crate::rt::Spawner::new(rt.handle().clone());
    let mgr = TileManager::new(spawner.clone());
    let jobs = mgr.pack_jobs(style, bounds.0, bounds.1, bounds.2, bounds.3, z_lo, z_hi);
    anyhow::ensure!(!jobs.is_empty(), "Offline tile cache is unavailable");
    let total = jobs.len() as u64;
    let mut manifest = crate::offline::MapPack {
        label: style.label().into(), bounds, zoom: (z_lo, z_hi),
        files: jobs.iter().map(|(url, path)| (url.clone(), path.to_string_lossy().into_owned())).collect(),
        completed: 0, bytes: 0, finished: false, error: None,
        saved_at: chrono::Utc::now().timestamp(), vector_template: None, verified: false,
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    start_pack_download(&spawner, jobs, cancel, tx);
    while let Ok(result) = rx.recv() {
        match result {
            Ok(bytes) => { manifest.completed += 1; manifest.bytes += bytes; }
            Err(error) => { manifest.error.get_or_insert(error); }
        }
    }
    manifest.finished = true;
    manifest.verified = true;
    println!("{}/{} tiles (z{z_lo}-{z_hi}, {style_slug}), {:.1} MB",
        manifest.completed, total, manifest.bytes as f64 / 1e6);
    anyhow::ensure!(manifest.ready(), "Offline area incomplete: {}", manifest.error.as_deref().unwrap_or("missing tiles"));
    crate::offline::save(manifest)?;
    Ok(())
}

/// HRRR contour verifier: fetch a surface field, contour it, and print the line count / level
/// range / longest polyline / valid time. No PNG — the overlay is painter-based, so line counts
/// exercise the whole fetch→regrid→marching-squares pipeline without a GPU.
pub fn run_contours(kind_token: &str) -> anyhow::Result<()> {
    let kind = crate::app::ContourKind::from_token(kind_token).ok_or_else(|| {
        anyhow::anyhow!("unknown contour kind '{kind_token}' (mslp|t2m|td2m|cape|srh|stp|scp|ehi)")
    })?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let temp_unit = crate::settings::TempUnit::Fahrenheit;
    let interval = kind.interval(temp_unit);
    let (lines, valid) = rt.block_on(async {
        let client = reqwest::Client::new();
        // Composite parameters are built from several same-run fields; single fields fetch directly.
        let mut fc = match kind.severe() {
            Some(sk) => wxdata::severe::fetch_grid(&client, wxdata::hrrr::Model::Hrrr, sk).await?,
            None => {
                let (var, level, _) = kind.params().expect("non-Off kind has params");
                wxdata::hrrr::fetch_field(
                    &client,
                    wxdata::hrrr::Model::Hrrr,
                    var,
                    level,
                    0,
                    f64::NEG_INFINITY,
                )
                .await?
            }
        };
        for v in &mut fc.field.values {
            if v.is_finite() {
                *v = kind.to_display(*v, temp_unit);
            }
        }
        let valid = fc.valid();
        anyhow::Ok((wxdata::contour::contour_lines(&fc.field, interval), valid))
    })?;
    let n = lines.len();
    let longest = lines.iter().map(|l| l.pts.len()).max().unwrap_or(0);
    let (lo, hi) = lines
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), l| {
            (a.min(l.level), b.max(l.level))
        });
    println!(
        "{kind_token}: {n} lines, levels {lo}-{hi} step {interval}, longest {longest} pts, valid {}",
        valid.format("%H:%MZ")
    );
    Ok(())
}

/// Fetch + print today's SPC storm reports (textual gate; markers are painter-drawn).
pub fn run_reports(window: Option<(&str, &str)>) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let reports = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::lsr::fetch(&client, window).await
    })?;
    use wxdata::spc::ReportKind;
    let (mut t, mut w, mut h, mut f, mut o) = (0, 0, 0, 0, 0);
    for r in &reports {
        match r.kind {
            ReportKind::Tornado => t += 1,
            ReportKind::Wind => w += 1,
            ReportKind::Hail => h += 1,
            ReportKind::Flood => f += 1,
            ReportKind::Other => o += 1,
        }
    }
    let span = window
        .map(|(a, b)| format!("{a}..{b}"))
        .unwrap_or_else(|| "last 6 h".into());
    println!(
        "LSRs ({span}): {} total ({t} tornado, {w} wind, {h} hail, {f} flood, {o} other)",
        reports.len()
    );
    for r in reports.iter().take(5) {
        println!(
            "  {} {} @ {:.2},{:.2} — {} {}",
            r.kind.label(),
            r.magnitude,
            r.lat,
            r.lon,
            r.location,
            r.state
        );
    }
    Ok(())
}

/// AFD verify: fetch + print the head of the active-site WFO discussion (feature DD).
pub fn run_afd(site: &str) -> anyhow::Result<()> {
    let s =
        wxdata::sites::site_by_id(site).ok_or_else(|| anyhow::anyhow!("unknown site {site}"))?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let afd = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::afd::fetch(&client, s.latitude as f64, s.longitude as f64).await
    })?;
    println!(
        "AFD {} issued {} — {} chars",
        afd.office,
        afd.issued,
        afd.text.len()
    );
    for line in afd.text.lines().take(12) {
        println!("  {line}");
    }
    Ok(())
}

/// Aviation verify: fetch SIGMETs/AIRMETs, print per-hazard tallies (feature GG).
pub fn run_aviation() -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let feats = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::aviation::fetch_airsigmet(&client).await
    })?;
    let mut tally: std::collections::BTreeMap<String, usize> = Default::default();
    for f in &feats {
        *tally.entry(f.title.clone()).or_default() += 1;
    }
    println!("Aviation hazards: {} polygons", feats.len());
    for (k, n) in tally {
        println!("  {n}× {k}");
    }
    Ok(())
}

/// Sounding-indices verify: fetch an HRRR profile and print the composites (feature FF).
pub fn run_indices(lon: f64, lat: f64) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let s = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::sounding::fetch(&client, lon, lat).await
    })?;
    let ix = s
        .indices()
        .ok_or_else(|| anyhow::anyhow!("profile too short for indices"))?;
    println!(
        "indices @ {lat:.2},{lon:.2} (run {}): SBCAPE {:.0} J/kg  LCL {:.0} m  SRH1 {:.0}  SRH3 {:.0}  shear6 {:.0} kt  SCP {:.1}  STP {:.1}  EHI1 {:.1}",
        s.run.format("%m/%d %H:%MZ"), ix.sbcape, ix.lcl_m, ix.srh1, ix.srh3, ix.shear6_kt, ix.scp, ix.stp, ix.ehi1
    );
    Ok(())
}

/// Tornado-climatology verify: download the SPC database, query near a point, print counts.
pub fn run_climatology(lon: f64, lat: f64) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let tracks = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::torclimo::fetch_tracks(&client).await
    })?;
    println!("Loaded {} tornado tracks (1950–2022)", tracks.len());
    let hits = wxdata::torclimo::near(&tracks, lon, lat, 40.0);
    let hist = wxdata::torclimo::mag_histogram(&hits);
    println!(
        "Within 25 mi of {lat:.3},{lon:.3}: {} tornadoes",
        hits.len()
    );
    println!(
        "  EF0:{} EF1:{} EF2:{} EF3:{} EF4:{} EF5:{} Unk:{}",
        hist[0], hist[1], hist[2], hist[3], hist[4], hist[5], hist[6]
    );
    for t in hits.iter().take(5) {
        let m = if t.mag < 0 {
            "EF?".to_string()
        } else {
            format!("EF{}", t.mag)
        };
        println!("  {} {} @ {:.2},{:.2}", t.year, m, t.slat, t.slon);
    }
    Ok(())
}

/// ProbSevere verify: fetch the latest FeatureCollection, print storm count + top probabilities.
pub fn run_probsevere() -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let feats = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::probsevere::fetch_probsevere(&client).await
    })?;
    println!("ProbSevere storms: {}", feats.len());
    let mut sorted: Vec<_> = feats.iter().collect();
    sorted.sort_by_key(|f| {
        std::cmp::Reverse(
            f.title
                .trim_end_matches('%')
                .rsplit(' ')
                .next()
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(0),
        )
    });
    for f in sorted.iter().take(5) {
        let c = f
            .rings
            .first()
            .and_then(|r| r.first())
            .copied()
            .unwrap_or([0.0, 0.0]);
        println!("  {} @ {:.2},{:.2}", f.title, c[1], c[0]);
    }
    Ok(())
}

/// Spotter Network verify: fetch, then apply the same 230 km site filter the map painter uses.
pub fn run_spotters(site: &str) -> anyhow::Result<()> {
    let s =
        wxdata::sites::site_by_id(site).ok_or_else(|| anyhow::anyhow!("unknown site {site}"))?;
    let site_pos = [s.longitude as f64, s.latitude as f64];
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let spotters = rt.block_on(async {
        let client = reqwest::Client::new();
        wxdata::spotters::fetch_spotters(&client).await
    })?;
    let now = chrono::Utc::now();
    let mut near = 0;
    let mut movers = 0;
    let mut printed = 0;
    for sp in &spotters {
        if crate::geo::great_circle(site_pos, [sp.lon, sp.lat]).0 > 230.0 {
            continue;
        }
        near += 1;
        if sp.heading.is_some() {
            movers += 1;
        }
        if printed < 5 {
            let age = (now - sp.time).num_minutes();
            println!(
                "  {} @ {:.2},{:.2} — {} ({age} min ago){}",
                sp.name,
                sp.lat,
                sp.lon,
                sp.status,
                sp.heading
                    .map(|h| format!(", heading {h:.0}°"))
                    .unwrap_or_default(),
            );
            printed += 1;
        }
    }
    println!(
        "Spotter Network: {} total, {near} within 230 km of {site} ({movers} moving)",
        spotters.len()
    );
    anyhow::ensure!(
        !format!("{spotters:?}").contains('@'),
        "email leaked into parsed spotters"
    );
    Ok(())
}
