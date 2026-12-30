use crate::level2;

use super::*;
use nexrad_model::data::{MomentData, RadialStatus};

fn ray(az: f32, elevation: f32, time: i64, number: u8) -> Radial {
    let data = MomentData::from_fixed_point(4, 2125, 250, 8, 2., 66., vec![0, 1, 106, 110]);
    Radial::new(
        time,
        1,
        az,
        0.5,
        RadialStatus::ScanStart,
        number,
        elevation,
        Some(data),
        None,
        None,
        None,
        None,
        None,
        None,
    )
}

#[test]
fn measured_grid_preserves_isolated_returns_and_gaps() {
    let s = Sweep::new(2, vec![ray(0., 0.6, 10, 2)]);
    let v = NativeVolume {
        lon: 0.,
        lat: 0.,
        cuts: vec![Cut::new(&s, 10, 20)],
    };
    for (n, nz, extent, height) in [
        (1, 3, 2.6, 1.),
        (3, 49, 2.6, 1.),
        (3, 3, f64::NAN, 1.),
        (3, 3, 2.6, f64::MIN_POSITIVE),
    ] {
        assert!(v.measured_grid(n, nz, extent, height).is_none());
    }
    let grid = v.measured_grid(3, 3, 2.6, 1.).unwrap();
    let expected = v.column_xy(0., 2.6).next().unwrap().1.unwrap();
    assert_eq!(expected.reflectivity, MomentValue::Value(20.));
    for (i, (sample, byte)) in grid.samples().zip(grid.texture()).enumerate() {
        assert_eq!(sample, (i == 7).then_some(expected));
        assert_eq!(byte != 0, i == 7);
    }
    // Folded and sub-threshold gates have provenance but no measured dBZ.
    for distance in [2.3, 2.1] {
        assert!(v
            .measured_grid(3, 3, distance, 1.)
            .unwrap()
            .texture()
            .iter()
            .all(|&p| p == 0));
    }
}

#[test]
fn peak_grid_preserves_strongest_source_and_excludes_old_or_future_rays() {
    let s = Sweep::new(
        2,
        vec![
            ray(0., 0.6, 10, 2),
            ray(90., 0.6, 9, 2),
            ray(180., 0.6, 11, 2),
        ],
    );
    let v = NativeVolume {
        lon: 0.,
        lat: 0.,
        cuts: vec![Cut::new(&s, 10, 10)],
    };
    let grid = v.peak_grid(3, 3, 4., 1.).unwrap();
    let b = grid.sample(7).unwrap();
    assert_eq!(grid.samples().flatten().count(), 1);
    assert_eq!(b.collected_ms, 10);
    assert_eq!(b.gate, 3);
    assert_eq!(b.slant_km, 2.875);
    assert_eq!(b.reflectivity, MomentValue::Value(22.));
    assert!(v.measured_grid(3, 3, 4., 1.).unwrap().sample(7).is_none());
}

#[test]
fn centered_gates_have_half_open_edges() {
    let g = |km| gate_index(km, 2.125, 0.25, 4);
    assert_eq!(g(1.999999), None);
    assert_eq!(g(2.), Some(0));
    assert_eq!(g(2.125), Some(0));
    assert_eq!(g(2.249999), Some(0));
    assert_eq!(g(2.25), Some(1));
    assert_eq!(g(2.999999), Some(3));
    assert_eq!(g(3.), None);
    assert_eq!(g(f64::NAN), None);
    assert_eq!(gate_index(2., 2., 0., 1), None);
}

#[test]
fn north_overlap_gaps_and_acquisition_window() {
    let s = Sweep::new(
        2,
        vec![
            ray(359.875, 0.6, 10, 2),
            ray(0.125, 0.7, 20, 2),
            ray(1., 0.5, 5, 2),
            ray(2., 0.5, 30, 2),
            ray(3., 0.5, 15, 1),
        ],
    );
    let c = Cut::new(&s, 10, 20);
    assert_eq!(c.ray(-0.01).unwrap().collection_timestamp(), 10);
    assert_eq!(c.ray(360.).unwrap().collection_timestamp(), 10);
    assert_eq!(c.ray(0.375).unwrap().collection_timestamp(), 20);
    for angle in [0.376, 1., 2., 3., 359.5, f64::NAN] {
        assert!(c.ray(angle).is_none());
    }
    assert_eq!(
        c.sample(2.1, 0.).unwrap().reflectivity,
        MomentValue::BelowThreshold
    );
    assert_eq!(
        c.sample(2.3, 0.).unwrap().reflectivity,
        MomentValue::RangeFolded
    );
    let beam = c.sample(2.6, 0.).unwrap();
    assert_eq!(beam.reflectivity, MomentValue::Value(20.));
    assert_eq!(beam.elevation_deg, 0.6);
    assert!(c.sample(3., 0.).is_none());
}

#[test]
#[ignore = "export independent Level II checks using HOOKECHO_VOLUME and HOOKECHO_COLUMN_CSV"]
fn recorded_native_columns() {
    use std::io::Write;
    let input = std::env::var_os("HOOKECHO_VOLUME").unwrap();
    let scan = level2::decode_volume(std::fs::read(input).unwrap()).unwrap();
    let chronology = level2::cut_chronology(&scan);
    let start = chronology.iter().map(|c| c.started_at_ms).min().unwrap();
    let end = chronology.last().unwrap().ended_at_ms;
    assert!(NativeVolume::new(&scan, start, start - 1).is_none());
    let v = NativeVolume::new(&scan, start, end).unwrap();
    let site = scan.site().unwrap();
    let path = std::env::var_os("HOOKECHO_COLUMN_CSV").unwrap();
    let mut file = std::io::BufWriter::new(std::fs::File::create_new(path).unwrap());
    writeln!(
        file,
        "cut,lon,lat,time_ms,azimuth,elevation,gate,slant_km,height_km,ref"
    )
    .unwrap();
    let mut outliers = 0;
    let mut missing = 0;
    let mut extra = 0;
    let mut gaps = 0;
    let mut different_ray = 0;
    let mut shifted_gates = 0;
    let mut centered_only = 0;
    let mut tilt_only = 0;
    let mut rows = 0;
    // Diagnose legacy display assignments separately from the research selection.
    for tilt in 0..level2::elevation_angles(&scan).len() {
        let Some(sweep) = level2::selected_sweep_at(&scan, Moment::Reflectivity, tilt, Some(end))
        else {
            continue;
        };
        let old = level2::native_gate_sampler(&scan, Moment::Reflectivity, tilt, None).unwrap();
        let grid = level2::bin_scan(&scan, Moment::Reflectivity, tilt).unwrap();
        let sources = level2::display_ref_rays(&scan, tilt, &grid);
        let cut = Cut::new(sweep, start, end);
        let mut inspect = |lon: f64, lat: f64| {
            let (range, bearing) = xsection::dist_bearing(v.lon, v.lat, lon, lat);
            let sample = cut.sample(range, bearing);
            let raw = old(lon, lat);
            let shown = grid.sample_at(lon, lat);
            let row = (bearing * grid.az_bins as f64 / 360.) as usize % grid.az_bins;
            if let Some(g) = raw {
                let r = cut.ray(bearing).unwrap();
                assert_eq!(
                    (r.collection_timestamp(), r.azimuth_angle_degrees()),
                    (g.collected_at.timestamp_millis(), g.azimuth_deg)
                );
                let m = r.reflectivity().unwrap();
                let centered = gate_index(
                    xsection::slant_from_ground_km(range, g.elevation_deg.into()),
                    m.first_gate_range_km(),
                    m.gate_interval_km(),
                    m.gate_count(),
                );
                centered_only += usize::from(centered != Some(g.gate));
                tilt_only += usize::from(centered != sample.map(|b| b.gate));
                shifted_gates += usize::from(Some(g.gate) != sample.map(|b| b.gate));
            }
            match (raw.and_then(|x| x.value), shown.and_then(|x| x.value)) {
                (Some(a), Some(b)) if (a - b).abs() > 0.51 => outliers += 1,
                (Some(_), None) => missing += 1,
                (None, Some(_)) => extra += 1,
                _ => return,
            }
            if let Some(g) = raw {
                assert_ne!(
                    sources[row],
                    Some((g.collected_at.timestamp_millis(), g.azimuth_deg))
                );
                different_ray += 1;
            } else {
                assert!(cut.ray(bearing).is_none());
                assert!(sample.is_none());
                gaps += 1;
            }
        };
        for i in -15..=15 {
            for j in -15..=15 {
                inspect(v.lon + f64::from(i) * 0.067, v.lat + f64::from(j) * 0.055);
            }
        }
    }
    for cut in &v.cuts {
        let number = cut.number;
        let clock = chronology
            .iter()
            .find(|clock| clock.elevation_number == number)
            .unwrap();
        let mut inspect = |lon: f64, lat: f64| {
            rows += 1;
            let sample = v.column(lon, lat).find(|(n, _)| *n == number).unwrap().1;
            write!(file, "{number},{lon},{lat},").unwrap();
            if let Some(b) = sample {
                assert!((clock.started_at_ms..=clock.ended_at_ms).contains(&b.collected_ms));
                let value = match b.reflectivity {
                    MomentValue::BelowThreshold => "below".into(),
                    MomentValue::RangeFolded => "folded".into(),
                    MomentValue::Value(dbz) => dbz.to_string(),
                };
                writeln!(
                    file,
                    "{},{},{},{},{},{},{}",
                    b.collected_ms,
                    b.azimuth_deg,
                    b.elevation_deg,
                    b.gate,
                    b.slant_km,
                    b.height_km,
                    value
                )
                .unwrap();
            } else {
                writeln!(file, ",,,,,,gap").unwrap();
            }
        };
        for i in -15..=15 {
            for j in -15..=15 {
                inspect(v.lon + f64::from(i) * 0.067, v.lat + f64::from(j) * 0.055);
            }
        }
        // Extra probes include long ranges, unsupported sectors and the north seam.
        for k in 0..360 {
            let az = (k as f64 + 0.987).to_radians();
            let arc = (1.93 + f64::from(k * 137 % 487)) / 6371.;
            let p = v.lat.to_radians();
            let lat = (p.sin() * arc.cos() + p.cos() * arc.sin() * az.cos()).asin();
            let lon = v.lon
                + (az.sin() * arc.sin() * p.cos())
                    .atan2(arc.cos() - p.sin() * lat.sin())
                    .to_degrees();
            inspect((lon + 180.).rem_euclid(360.) - 180., lat.to_degrees());
        }
    }
    file.flush().unwrap();
    assert_eq!(rows, v.cuts.len() * 1321);
    eprintln!(
        "{} {} cuts, {rows} checks, {outliers} outliers + {missing} native-only + {extra} binned-only = {different_ray} different assignments + {gaps} azimuth gaps. {centered_only} center changes, {tilt_only} elevation changes, {shifted_gates} net gate changes",
        site.identifier_string(),
        v.cuts.len()
    );
}

#[test]
#[ignore = "requires two consecutive same-site Level II files in HOOKECHO_VOLUME and HOOKECHO_NEXT_VOLUME"]
fn partial_volume_ignores_retained_rays() {
    let load = |name: &str| {
        level2::decode_volume(std::fs::read(std::env::var_os(name).unwrap()).unwrap()).unwrap()
    };
    let prior = load("HOOKECHO_VOLUME");
    let next = load("HOOKECHO_NEXT_VOLUME");
    assert_eq!(
        prior.site().unwrap().identifier(),
        next.site().unwrap().identifier()
    );
    assert_eq!(
        prior.coverage_pattern_number(),
        next.coverage_pattern_number()
    );
    let sweep = next.sweeps().first().unwrap();
    let start = sweep
        .radials()
        .iter()
        .map(|r| r.collection_timestamp())
        .min()
        .unwrap();
    let count = sweep.radials().len();
    for length in [count / 8, count / 2, count - 1, count] {
        let partial = Scan::with_site(
            next.site().unwrap().clone(),
            next.coverage_pattern().clone(),
            vec![Sweep::new(
                sweep.elevation_number(),
                sweep.radials()[..length].to_vec(),
            )],
        );
        let end = level2::cut_chronology(&partial)[0].ended_at_ms;
        let (merged, _) = crate::live::merge_scan(&prior, partial.clone());
        let retained = merged
            .sweeps()
            .iter()
            .flat_map(|s| s.radials())
            .filter(|r| r.collection_timestamp() < start)
            .count();
        assert!(retained > 0);
        let current = NativeVolume::new(&partial, start, end).unwrap();
        let stitched = NativeVolume::new(&merged, start, end).unwrap();
        assert_eq!(stitched.cuts.len(), 1);
        let mut covered = 0;
        for i in 0..1440 {
            let az = (i as f64 * 0.25 + 0.125).to_radians();
            for range in [5., 25., 100., 200.] {
                let (x, y) = (az.sin() * range, az.cos() * range);
                let actual = stitched.column_xy(x, y).collect::<Vec<_>>();
                assert_eq!(actual, current.column_xy(x, y).collect::<Vec<_>>());
                if let Some(b) = actual[0].1 {
                    assert!((start..=end).contains(&b.collected_ms));
                    covered += 1;
                }
            }
        }
        assert!(covered > 0 && (length > count / 2 || covered < 4000));
        eprintln!(
            "{length}/{count} rays, {retained} retained, {covered}/5760 supported, 0 differences"
        );
    }
}

// Compare sampling a single point per column against pooling actual gate
// centers. This is an intensity summary for a voxel volume, not a point value.
#[test]
#[ignore = "requires HOOKECHO_VOLUME"]
fn recorded_grid_fidelity() {
    let scan =
        level2::decode_volume(std::fs::read(std::env::var_os("HOOKECHO_VOLUME").unwrap()).unwrap())
            .unwrap();
    let cuts = level2::cut_chronology(&scan);
    let start = cuts.iter().map(|c| c.started_at_ms).min().unwrap();
    let v = NativeVolume::new(&scan, start, cuts.last().unwrap().ended_at_ms).unwrap();
    let mut expected = f32::NEG_INFINITY;
    let mut gates = 0;
    let mut native_max = vec![f32::NEG_INFINITY; 65 * 65 * 25];
    for cut in &v.cuts {
        let sweep = scan
            .sweeps()
            .iter()
            .find(|s| s.elevation_number() == cut.number)
            .unwrap();
        for ray in sweep.radials() {
            let Some(data) = ray.reflectivity() else {
                continue;
            };
            let azimuth = f64::from(ray.azimuth_angle_degrees()).to_radians();
            let el = f64::from(ray.elevation_angle_degrees()).to_radians();
            for (i, value) in data.iter().enumerate() {
                let MomentValue::Value(dbz) = value else {
                    continue;
                };
                let range = data.first_gate_range_km() + i as f64 * data.gate_interval_km();
                let radius = xsection::R_EFF_KM;
                let horiz = range * el.cos();
                let vert = radius + range * el.sin();
                let ground = radius * horiz.atan2(vert);
                let z = vert.hypot(horiz) - radius;
                let x = ground * azimuth.sin();
                let y = ground * azimuth.cos();
                if x.abs() > 150. || y.abs() > 150. || !(0.0..=18.).contains(&z) {
                    continue;
                }
                gates += 1;
                expected = expected.max(dbz);
                let horizontal = |v: f64| ((v + 150.) / 4.6875).round() as usize;
                let idx = ((z / 0.75).round() as usize * 65 + horizontal(y)) * 65 + horizontal(x);
                native_max[idx] = native_max[idx].max(dbz);
            }
        }
    }
    let peaks = v.peak_grid(65, 25, 150., 18.).unwrap();
    assert_eq!(peaks.aggregation(), Aggregation::Peak);
    for (b, &reference) in peaks.samples().zip(&native_max) {
        assert_eq!(
            b.map(|beam| beam.reflectivity),
            reference
                .is_finite()
                .then_some(MomentValue::Value(reference))
        );
    }
    if let Some(path) = std::env::var_os("HOOKECHO_PEAK_CSV") {
        use std::io::Write;
        let mut file = std::io::BufWriter::new(std::fs::File::create_new(path).unwrap());
        writeln!(file, "index,cut,time_ms,azimuth,gate,height,ref").unwrap();
        for (i, b) in peaks.samples().enumerate() {
            let Some(b) = b else { continue };
            let MomentValue::Value(dbz) = b.reflectivity else {
                panic!("unmeasured peak")
            };
            writeln!(
                file,
                "{i},{},{},{},{},{},{dbz}",
                b.cut, b.collected_ms, b.azimuth_deg, b.gate, b.height_km
            )
            .unwrap();
        }
        file.flush().unwrap();
    }
    let point = v.measured_grid(65, 25, 150., 18.).unwrap();
    let mut missing = 0;
    let mut stronger = 0;
    let mut outside = 0;
    let mut measured = 0;
    let mut max_dbz = f32::NEG_INFINITY;
    let mut max_delta = 0f32;
    for (i, &peak) in native_max.iter().enumerate() {
        let dbz = point.sample(i).and_then(|b| match b.reflectivity {
            MomentValue::Value(x) => Some(x),
            _ => None,
        });
        if let Some(x) = dbz {
            max_dbz = max_dbz.max(x);
        }
        if !peak.is_finite() {
            outside += usize::from(dbz.is_some());
            continue;
        }
        measured += 1;
        if let Some(x) = dbz {
            stronger += usize::from(peak - x > 0.51);
            max_delta = max_delta.max(peak - x);
        } else {
            missing += 1;
        }
    }
    eprintln!(
        "grid gates {gates} occupied {measured} missing {missing} stronger {stronger} outside {outside} max {expected} sampled {max_dbz} largest {max_delta}"
    );
    assert!(expected.is_finite() && max_dbz.is_finite());
}

/// How far from the displayed node was the actual winning gate, and what
/// would be lost by probing only that node? 40 dBZ is a comparison level.
#[test]
#[ignore = "requires HOOKECHO_VOLUME"]
fn recorded_resolution_sensitivity() {
    let scan =
        level2::decode_volume(std::fs::read(std::env::var_os("HOOKECHO_VOLUME").unwrap()).unwrap())
            .unwrap();
    let cuts = level2::cut_chronology(&scan);
    let start = cuts.iter().map(|c| c.started_at_ms).min().unwrap();
    let end = cuts.last().unwrap().ended_at_ms;
    let v = NativeVolume::new(&scan, start, end).unwrap();
    let mut reference_max = None;
    for (n, nz) in [(65, 25), (129, 37), (191, 47)] {
        let peaks = v.peak_grid(n, nz, 150., 18.).unwrap();
        let center = v.measured_grid(n, nz, 150., 18.).unwrap();
        let dx = 300. / (n - 1) as f64;
        let dz = 18. / (nz - 1) as f64;
        let mut occupied = 0;
        let mut strong = 0;
        let mut missed = 0;
        let mut horizontal = 0_f64;
        let mut vertical = 0_f64;
        let mut max_dbz = f32::NEG_INFINITY;
        let mut max_error = 0_f32;
        let (low, high) = Moment::Reflectivity.value_range();
        for (i, (beam, idx)) in peaks.samples().zip(peaks.texture()).enumerate() {
            let Some(b) = beam else {
                assert_eq!(idx, 0);
                continue;
            };
            let MomentValue::Value(dbz) = b.reflectivity else {
                panic!("invalid gate")
            };
            occupied += 1;
            max_dbz = max_dbz.max(dbz);
            let reconstructed = low + f32::from(idx - 2) * (high - low) / 253.;
            max_error = max_error.max((dbz - reconstructed).abs());
            let ground = xsection::ground_from_slant_km(b.slant_km, b.elevation_deg.into());
            let (east, north) = f64::from(b.azimuth_deg).to_radians().sin_cos();
            let x = (i % n) as f64 * dx - 150.;
            let y = (i / n % n) as f64 * dx - 150.;
            let z = (i / (n * n)) as f64 * dz;
            horizontal = horizontal.max((x - east * ground).hypot(y - north * ground));
            vertical = vertical.max((z - b.height_km).abs());
            if dbz >= 40. {
                strong += 1;
                if !matches!(center.sample(i).map(|p| p.reflectivity), Some(MomentValue::Value(value)) if value >= 40.)
                {
                    missed += 1;
                }
            }
        }
        assert!(occupied > 0);
        assert_eq!(*reference_max.get_or_insert(max_dbz), max_dbz);
        assert!(horizontal <= dx / std::f64::consts::SQRT_2 + 1e-8);
        assert!(vertical <= dz / 2. + 1e-8);
        assert!(max_error <= (high - low) / 506. + 1e-5);
        let Samples::Peak { winners, sources } = &peaks.samples else {
            unreachable!()
        };
        let bytes = winners.capacity() * size_of::<Option<Winner>>()
            + sources.capacity() * size_of::<Source>();
        assert!(bytes < n * n * nz * size_of::<Option<Beam>>());
        eprintln!(
            "resolution {n} nz {nz} occupied {occupied} strong {strong} missed {missed} horizontal {horizontal:.6} vertical {vertical:.6} quantization {max_error:.6} bytes {bytes}"
        );
    }
}

#[test]
fn offset_window_preserves_gate_identity_and_collection_bounds() {
    let s = Sweep::new(2, vec![ray(0., 0.6, 10, 2), ray(180., 0.6, 11, 2)]);
    let v = NativeVolume {
        lon: 0.,
        lat: 0.,
        cuts: vec![Cut::new(&s, 10, 11)],
    };
    assert_eq!(v.acquisition().collect::<Vec<_>>(), [(2, 10, 11)]);
    assert!(v.peak_window([f64::NAN, 0.], 3, 3, 1., 1.).is_none());
    let north = v.peak_window([0., 2.875], 3, 3, 0.1, 1.).unwrap();
    let south = v.peak_window([0., -2.875], 3, 3, 0.1, 1.).unwrap();
    for (grid, time) in [(north, 10), (south, 11)] {
        let b = grid.sample(4).unwrap();
        assert_eq!(grid.samples().flatten().count(), 1);
        assert_eq!((b.gate, b.collected_ms), (3, time));
        assert_eq!(b.reflectivity, MomentValue::Value(22.));
        assert!(grid.sample(27).is_none());
    }
}

/// Remove a complete middle elevation, then replay its rays out of order.
#[test]
#[ignore = "requires HOOKECHO_VOLUME (KTLX)"]
fn recorded_interrupted_volume_preserves_real_gaps() {
    let scan =
        level2::decode_volume(std::fs::read(std::env::var_os("HOOKECHO_VOLUME").unwrap()).unwrap())
            .unwrap();
    let all = NativeVolume::new(&scan, i64::MIN, i64::MAX).unwrap();
    let (number, first, last) = all.acquisition().nth(all.cuts.len() / 2).unwrap();
    let build = |sweeps| {
        Scan::with_site(
            scan.site().unwrap().clone(),
            scan.coverage_pattern().clone(),
            sweeps,
        )
    };
    let missing = build(
        scan.sweeps()
            .iter()
            .rev()
            .filter(|s| s.elevation_number() != number)
            .cloned()
            .collect(),
    );
    let gap = NativeVolume::new(&missing, i64::MIN, i64::MAX).unwrap();
    assert!(gap
        .acquisition()
        .eq(all.acquisition().filter(|c| c.0 != number)));
    let grid = all.peak_grid(65, 25, 150., 18.).unwrap();
    let reduced = gap.peak_grid(65, 25, 150., 18.).unwrap();
    let mut lost = 0;
    for (before, after) in grid.samples().zip(reduced.samples()) {
        assert!(!after.is_some_and(|b| b.cut == number));
        if before.is_some_and(|b| b.cut == number) {
            lost += usize::from(after.is_none());
        } else {
            assert_eq!(before, after);
        }
    }
    assert!(lost > 0);
    let rays = scan
        .sweeps()
        .iter()
        .find(|s| s.elevation_number() == number)
        .unwrap()
        .radials();
    let mid = rays.len() / 2;
    let chunk = |r: &[Radial]| build(vec![Sweep::new(number, r.to_vec())]);
    let later = chunk(&rays[mid..]);
    let earlier = chunk(&rays[..mid]);
    let whole = chunk(rays);
    let stitched = crate::live::merge_scan(&later, earlier.clone()).0;
    let replayed = crate::live::merge_scan(&stitched, later.clone()).0;
    for (source, end) in [
        (&earlier, rays[mid - 1].collection_timestamp()),
        (&stitched, last),
        (&replayed, last),
    ] {
        let expected = NativeVolume::new(&whole, first, end).unwrap();
        let actual = NativeVolume::new(source, first, last).unwrap();
        assert!(expected.acquisition().eq(actual.acquisition()));
        let a = expected.peak_grid(65, 25, 150., 18.).unwrap();
        let b = actual.peak_grid(65, 25, 150., 18.).unwrap();
        assert!(a.samples().eq(b.samples()));
    }
    eprintln!("cut {number} omitted: {lost} empty nodes, reordered and duplicate replay matched");
}

#[test]
#[ignore = "requires HOOKECHO_VOLUME and HOOKECHO_OBJECT for a completed NEXRAD file"]
fn recorded_completed() {
    let id = level2::Identifier::new(std::env::var("HOOKECHO_OBJECT").unwrap());
    let bytes = std::fs::read(std::env::var_os("HOOKECHO_VOLUME").unwrap()).unwrap();
    let scan = level2::decode_volume(bytes.clone()).unwrap();
    let site = scan.site().unwrap();
    let start = id.date_time().unwrap().timestamp_millis();
    let station = id.site().unwrap();
    let run = |scan: &Scan, name: &str, time| {
        snapshot::completed(
            scan,
            name,
            time,
            site.longitude().into(),
            site.latitude().into(),
        )
    };
    let (meta, records) = run(&scan, station, start).unwrap();
    assert_eq!(records.len(), meta["count"].as_u64().unwrap() as usize * 32);
    assert!(run(&scan, "XXXX", start).is_err());
    assert!(run(&scan, station, start + 60_000).is_err());
    // Depending on the compression boundary the decoder can either fail
    // outright or return partial sweeps. Neither can become a live snapshot.
    for percent in [10, 50, 90] {
        if let Ok(partial) = level2::decode_volume(bytes[..bytes.len() * percent / 100].to_vec()) {
            assert!(run(&partial, station, start).is_err());
        }
    }
    for sweeps in [
        &scan.sweeps()[1..],
        &scan.sweeps()[..scan.sweeps().len() - 1],
    ] {
        let partial = Scan::with_site(
            site.clone(),
            scan.coverage_pattern().clone(),
            sweeps.to_vec(),
        );
        assert!(run(&partial, station, start).is_err());
    }
}

#[test]
#[ignore = "requires a local completed Level II archive"]
fn archive_products() {
    let name = std::env::var("HOOKECHO_OBJECT").unwrap();
    let id = level2::Identifier::new(name.clone());
    let bytes = std::fs::read(std::env::var_os("HOOKECHO_VOLUME").unwrap()).unwrap();
    let site = id.site().unwrap();
    let start = id.date_time().unwrap().timestamp_millis();
    for moment in [
        Moment::Reflectivity,
        Moment::Velocity,
        Moment::CorrelationCoefficient,
        Moment::SpectrumWidth,
        Moment::DifferentialReflectivity,
        Moment::SpecificDifferentialPhase,
    ] {
        let scan = level2::decode_volume(bytes.clone()).unwrap();
        let (lon, lat) = match site {
            "KFWS" => (-96.75, 32.91),
            _ => (-97.5, 35.33),
        };
        let result = snapshot::from_archive(scan, site, start, lon, lat, moment);
        if name.starts_with("KTLX1999")
            && matches!(
                moment,
                Moment::CorrelationCoefficient
                    | Moment::DifferentialReflectivity
                    | Moment::SpecificDifferentialPhase
            )
        {
            assert!(result.is_err());
            continue;
        }
        let (meta, records) = result.unwrap();
        eprintln!("{moment:?} {} {}", meta["count"], meta["peak"]);
        assert_eq!(meta["count"].as_u64().unwrap() as usize * 32, records.len());

        // Re-find source gates by cut, time, and exact transmitted azimuth,
        // independently of the Cartesian gridding and ranking.
        let source = level2::decode_volume(bytes.clone()).unwrap();
        let rays: std::collections::HashMap<_, _> = source
            .sweeps()
            .iter()
            .flat_map(|s| s.radials())
            .map(|r| {
                let key = (
                    r.elevation_number(),
                    r.collection_timestamp(),
                    r.azimuth_angle_degrees().to_bits(),
                );
                (key, r)
            })
            .collect();
        for record in records.as_chunks::<32>().0.iter().step_by(101) {
            let word = |i| u32::from_le_bytes(record[i..i + 4].try_into().unwrap());
            let ms = meta["first"].as_i64().unwrap() + i64::from(word(24));
            let ray = rays[&(record[30], ms, word(8))];
            let gate = u16::from_le_bytes([record[28], record[29]]) as usize;
            let sample = moment.select(ray).unwrap().iter().nth(gate);
            let Some(MomentValue::Value(value)) = sample else {
                panic!("Expected a measured gate");
            };
            if moment == Moment::SpecificDifferentialPhase {
                // KDP has a phase source gate but a derived output value.
                let data = moment.select(ray).unwrap();
                let z = ray.reflectivity().unwrap();
                let cc = ray.correlation_coefficient().unwrap();
                assert_eq!(data.first_gate_range_km(), z.first_gate_range_km());
                assert_eq!(data.first_gate_range_km(), cc.first_gate_range_km());
                assert_eq!(data.gate_interval_km(), z.gate_interval_km());
                assert_eq!(data.gate_interval_km(), cc.gate_interval_km());
                let phase: Vec<_> =
                    data.iter()
                        .zip(z.iter())
                        .zip(cc.iter())
                        .map(|v| match v {
                            (
                                (MomentValue::Value(p), MomentValue::Value(z)),
                                MomentValue::Value(c),
                            ) if z >= 10. && c >= 0.8 => Some(p),
                            _ => None,
                        })
                        .collect();
                assert_eq!(phase[gate], Some(value));
                let derived = crate::kdp::from_differential_phase(
                    &phase,
                    1,
                    phase.len(),
                    data.gate_interval_km() as f32,
                );
                assert!((-10.0..=15.0).contains(&derived[gate].unwrap()));
                assert_eq!(derived[gate].unwrap().to_bits(), word(4));
            } else {
                assert_eq!(value.to_bits(), word(4));
            }
        }
    }
}
