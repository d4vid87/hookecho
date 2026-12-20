//! 3D reflectivity volume: resample the stacked radar tilts onto a regular Cartesian grid
//! (radar-relative km) for GPU raymarching. Reuses the same 4/3-earth beam geometry and
//! per-column vertical interpolation as the cross-section reconstruction.

use crate::level2::{BinnedSweep, Moment, Scan};
use crate::task::for_each_row;
use crate::xsection::{beam_height_from_sin, sample_profile};
use std::sync::Arc;

#[cfg(any(test, feature = "experimental-volume"))]
pub mod native;

/// A regular Cartesian reflectivity grid centered on the radar. `data` is the normalized
/// reflectivity index (`0` = empty, `2..=255` = dBZ over the REF range), laid out
/// `x + n*y + n*n*z` so it uploads directly as a `width=n, height=n, depth=nz` 3D texture.
/// x = east, y = north, z = up.
#[cfg_attr(target_arch = "wasm32", derive(serde::Serialize, serde::Deserialize))]
pub struct Volume3d {
    #[cfg_attr(target_arch = "wasm32", serde(with = "crate::worker_array"))]
    pub data: Vec<u8>,
    pub n: usize,
    pub nz: usize,
    /// Half-width of the horizontal box (km); x,y span `[-half_km, +half_km]`.
    pub half_km: f32,
    /// Top of the box (km); z spans `[0, top_km]`.
    pub top_km: f32,
    pub value_min: f32,
    pub value_max: f32,
}

struct Tilt<'a> {
    sweep: &'a BinnedSweep,
    sin: f64,
}

/// Horizontal geometry shared by the 3D texture and the altitude slice. Both
/// use the first sweep's value scale and the same Cartesian slant projection.
struct Grid<'a> {
    axis: Vec<f64>,
    tilts: Vec<Tilt<'a>>,
    values: [f32; 256],
}

impl<'a> Grid<'a> {
    fn new(sweeps: &'a [BinnedSweep], n: usize, half_km: f32) -> Self {
        let axis = (0..n)
            .map(|i| -half_km as f64 + 2.0 * half_km as f64 * i as f64 / (n - 1) as f64)
            .collect();
        let tilts = sweeps
            .iter()
            .map(|sweep| {
                let angle = (sweep.elevation_deg as f64).to_radians();
                Tilt {
                    sweep,
                    sin: angle.sin(),
                }
            })
            .collect();
        let min = sweeps[0].value_min;
        let span = (sweeps[0].value_max - min).max(f32::EPSILON);
        let values = std::array::from_fn(|idx| min + (idx as f32 - 2.0) / 253.0 * span);
        Self {
            axis,
            tilts,
            values,
        }
    }

    fn profile(&self, x: f64, y: f64, samples: &mut Vec<(f64, f32)>) {
        samples.clear();
        let ground = (x * x + y * y).sqrt();
        if ground < 0.5 {
            return; // cone of silence at the radar
        }
        let turn = x.atan2(y).to_degrees().rem_euclid(360.0) / 360.0;
        let slant_for = crate::xsection::slant_at_range(ground);
        for tilt in &self.tilts {
            let s = tilt.sweep;
            let slant = slant_for(s.elevation_deg as f64);
            let gate = ((slant - s.first_gate_km as f64)
                / s.gate_interval_km.max(f32::EPSILON) as f64)
                .floor();
            if gate < 0.0 || gate as usize >= s.gate_count {
                continue;
            }
            let bin = ((turn * s.az_bins as f64) as usize) % s.az_bins;
            let idx = s.data[bin * s.gate_count + gate as usize];
            if idx >= 2 {
                samples.push((
                    beam_height_from_sin(slant, tilt.sin),
                    self.values[idx as usize],
                ));
            }
        }
        samples.sort_by(|p, q| p.0.partial_cmp(&q.0).unwrap_or(std::cmp::Ordering::Equal));
    }
}

/// Build an `n × n × nz` reflectivity volume out to `half_km` horizontally and `top_km` up.
/// Returns `None` if there are no sweeps.
pub fn build(
    sweeps: &[BinnedSweep],
    n: usize,
    nz: usize,
    half_km: f32,
    top_km: f32,
) -> Option<Volume3d> {
    let s0 = sweeps.first()?;
    let (value_min, value_max) = (s0.value_min, s0.value_max);
    let span = (value_max - value_min).max(f32::EPSILON);
    let n = n.max(2);
    let nz = nz.max(2);
    let mut data = vec![0u8; n * n * nz];

    let grid = Grid::new(sweeps, n, half_km);
    let heights: Vec<_> = (0..nz)
        .map(|k| top_km as f64 * k as f64 / (nz - 1) as f64)
        .collect();
    // Group matching rows across texture layers. Each worker writes directly
    // into the final z-major texture without copying or transposing voxels.
    let mut rows: Vec<_> = (0..n).map(|_| Vec::with_capacity(nz)).collect();
    for layer in data.chunks_exact_mut(n * n) {
        for (row, slice) in rows.iter_mut().zip(layer.chunks_exact_mut(n)) {
            row.push(slice);
        }
    }
    for_each_row(rows.into_iter(), |(j, mut row)| {
        let mut samples = Vec::with_capacity(sweeps.len());
        for (i, &x) in grid.axis.iter().enumerate() {
            grid.profile(x, grid.axis[j], &mut samples);
            if samples.is_empty() {
                continue;
            }
            // Ascending levels only need the current bracket and higher beams.
            let mut profile = samples.as_slice();
            for (&z, layer) in heights.iter().zip(&mut row) {
                while top_km >= 0.0 && profile.len() > 1 && profile[1].0 < z {
                    profile = &profile[1..];
                }
                if let Some(v) = sample_profile(profile, z) {
                    let t = ((v - value_min) / span).clamp(0.0, 1.0);
                    layer[i] = 2 + (t * 253.0) as u8;
                }
            }
        }
    });

    Some(Volume3d {
        data,
        n,
        nz,
        half_km,
        top_km,
        value_min,
        value_max,
    })
}

/// Prepare both the polar tilts and the Cartesian grid away from map input.
pub async fn prepare(scan: Arc<Scan>, moment: Moment, n: usize, nz: usize) -> anyhow::Result<Volume3d> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        crate::task::blocking_limited(&SLOTS, move || build_scan(&scan, moment, n, nz)).await?
    }
    #[cfg(target_arch = "wasm32")]
    {
        let request = postcard::to_allocvec(&(scan.as_ref(), moment, n, nz))?;
        let bytes = crate::task::timeout(
            std::time::Duration::from_secs(60), crate::wasm_worker::build_volume3d(request),
        )
        .await?
        .map_err(|error| anyhow::anyhow!("{error}"))?;
        Ok(postcard::from_bytes(&bytes)?)
    }
}

fn build_scan(scan: &Scan, moment: Moment, n: usize, nz: usize) -> anyhow::Result<Volume3d> {
    let tilts = crate::level2::elevation_angles(scan);
    let sweeps: Vec<_> = (0..tilts.len())
        .filter_map(|tilt| crate::level2::bin_scan(scan, moment, tilt).ok())
        .collect();
    build(&sweeps, n, nz, 150.0, 18.0)
        .ok_or_else(|| anyhow::anyhow!("No usable sweeps for this 3D product"))
}

#[cfg(target_arch = "wasm32")]
pub fn build_worker(payload: Vec<u8>) -> anyhow::Result<Vec<u8>> {
    let (scan, moment, n, nz): (Scan, Moment, usize, usize) = postcard::from_bytes(&payload)?;
    anyhow::ensure!((2..=192).contains(&n) && (2..=48).contains(&nz), "Invalid 3D radar grid dimensions");
    Ok(postcard::to_allocvec(&build_scan(&scan, moment, n, nz)?)?)
}

/// A constant-altitude PPI (CAPPI): an `n × n` horizontal slice of reflectivity (dBZ) at a fixed
/// altitude, radar-centered. `dbz[x + n*y]` with row 0 = north (y inverted for image display).
pub struct Cappi {
    pub n: usize,
    pub half_km: f32,
    pub alt_km: f32,
    /// dBZ per cell, `None` where no beam sampled that altitude.
    pub dbz: Vec<Option<f32>>,
}

/// Re-slice the stacked tilts at a single altitude `alt_km` into an `n × n` CAPPI out to
/// `half_km`. Mirrors [`build`]'s inner column loop but samples one height. `None` if no sweeps.
pub fn cappi(sweeps: &[BinnedSweep], alt_km: f32, n: usize, half_km: f32) -> Option<Cappi> {
    sweeps.first()?;
    let n = n.max(2);
    let mut dbz = vec![None; n * n];
    let grid = Grid::new(sweeps, n, half_km);
    for_each_row(dbz.chunks_exact_mut(n), |(j, row)| {
        let mut samples = Vec::with_capacity(sweeps.len());
        // Row 0 = north: invert y so the image displays north-up.
        for (cell, &x) in row.iter_mut().zip(&grid.axis) {
            grid.profile(x, -grid.axis[j], &mut samples);
            *cell = sample_profile(&samples, alt_km as f64);
        }
    });

    Some(Cappi {
        n,
        half_km,
        alt_km,
        dbz,
    })
}

/// Clip slab that isolates one storm inside the volume box, in the `[x0, x1, y0, y1, z0, z1]`
/// fractions [`crate::volume3d`]'s consumers use.
///
/// `dx_km`/`dy_km` are the storm's offset east and north of the radar, `pad_km` the half-width to
/// keep around it. The vertical span is left alone: the whole point of looking at a storm in 3D is
/// its depth, so cropping height would throw away the answer.
pub fn clip_around(half_km: f32, dx_km: f32, dy_km: f32, pad_km: f32) -> [f32; 6] {
    // The box spans [-half_km, +half_km] in x and y, mapped onto 0..1.
    let frac = |km: f32| ((km + half_km) / (2.0 * half_km)).clamp(0.0, 1.0);
    let pad = (pad_km / (2.0 * half_km)).clamp(0.0, 0.5);
    let span = |c: f32| {
        let (mut lo, mut hi) = (c - pad, c + pad);
        // A storm near the edge of the box slides its window inward rather than shrinking it.
        if lo < 0.0 {
            (lo, hi) = (0.0, (2.0 * pad).min(1.0));
        } else if hi > 1.0 {
            (lo, hi) = ((1.0 - 2.0 * pad).max(0.0), 1.0);
        }
        (lo, hi)
    };
    let (x0, x1) = span(frac(dx_km));
    let (y0, y1) = span(frac(dy_km));
    [x0, x1, y0, y1, 0.0, 1.0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level2::{BinnedSweep, Moment};

    /// A synthetic single-tilt sweep with one hot gate at a known azimuth/range.
    fn sweep(elev: f32) -> BinnedSweep {
        let (az_bins, gate_count) = (720usize, 200usize);
        let mut data = vec![0u8; az_bins * gate_count];
        // Strong echo in an east-facing wedge (az ~75°..105° → bins 150..210) at ~40..60 km.
        for bin in 150..210 {
            for g in 40..60 {
                data[bin * gate_count + g] = 200;
            }
        }
        let (value_min, value_max) = Moment::Reflectivity.value_range();
        BinnedSweep {
            data16: None,
            moment: Moment::Reflectivity,
            az_bins,
            gate_count,
            data,
            first_gate_km: 0.0,
            gate_interval_km: 1.0,
            radar_lat: 35.0,
            radar_lon: -97.0,
            elevation_deg: elev,
            value_min,
            value_max,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn prepared_volume_matches_original_tilt_build() {
        let scan = Arc::new(crate::level2::decode_volume(
            include_bytes!("../tests/data/kdmx-one-sweep.bin").to_vec(),
        ).unwrap());
        let moment = Moment::Reflectivity;
        let sweeps = [crate::level2::bin_scan(&scan, moment, 0).unwrap()];
        let expected = build(&sweeps, 16, 8, 150.0, 18.0).unwrap();
        let actual = prepare(scan, moment, 16, 8).await.unwrap();
        assert_eq!(actual.data, expected.data);
        assert_eq!((actual.value_min, actual.value_max), (expected.value_min, expected.value_max));
    }

    #[test]
    fn distant_beam_uses_curved_earth_and_preserves_missing_gates() {
        let mut s = sweep(6.);
        s.gate_interval_km = 0.25;
        s.gate_count = 1000;
        s.data = vec![0; s.az_bins * s.gate_count];
        let range = 190.;
        let slant = crate::xsection::slant_from_ground_km(range, 6.);
        let gate = (slant / 0.25).floor() as usize;
        assert_ne!(
            gate,
            (range / 6f64.to_radians().cos() / 0.25).round() as usize
        );
        let i = s.az_bins / 4 * s.gate_count + gate;
        for code in [0, 1, 166] {
            s.data[i] = code;
            let mut column = Vec::new();
            Grid::new(std::slice::from_ref(&s), 3, 200.).profile(range, 0., &mut column);
            assert_eq!(column.len(), usize::from(code >= 2));
            if code >= 2 {
                // Law of sines on the effective-earth triangle, independent of
                // the production slant-range and height calculations.
                let r = 6371. * 4. / 3.;
                let e = 6f64.to_radians();
                let height = r * e.cos() / (e + range / r).cos() - r;
                assert!((column[0].0 - height).abs() < 1e-8);
            }
        }
    }

    #[test]
    #[ignore = "requires HOOKECHO_VOLUME, an uncompressed multi-tilt dual-pol Level II archive"]
    fn recorded_volume_audit() {
        use crate::level2::{self, Moment::*};
        use std::io::Write;

        // Optional input to scripts/checks/volume-reference.py. Never replace
        // an existing file or include these rows in a production build.
        let mut export = std::env::var_os("HOOKECHO_GATE_CSV")
            .map(|path| std::io::BufWriter::new(std::fs::File::create_new(path).unwrap()));
        let scan =
            level2::decode_volume(std::fs::read(std::env::var("HOOKECHO_VOLUME").unwrap()).unwrap())
                .unwrap();
        let mut sweeps = Vec::new();
        let mut oldest = i64::MAX;
        let mut newest = i64::MIN;
        let mut pairs = 0;
        let mut compared = 0;
        let mut disagreements = 0;
        let mut missing = 0;
        let mut native_absent = 0;
        let mut max_delta = 0.0_f32;
        let mut revisits = 0;
        let mut different_ray = 0;
        let mut same_ray_errors = 0;
        let cuts = level2::cut_chronology(&scan);
        for cut in &cuts {
            for tilt in 0..level2::elevation_angles(&scan).len() {
                let Some(sample) =
                    level2::observation_time_at(&scan, Reflectivity, tilt, Some(cut.ended_at_ms))
                else {
                    continue;
                };
                assert!(sample.newest_radial_ms <= cut.ended_at_ms);
            }
        }
        for tilt in 0..level2::elevation_angles(&scan).len() {
            let Some(ref_time) = level2::observation_time_at(&scan, Reflectivity, tilt, None) else {
                continue;
            };
            oldest = oldest.min(ref_time.oldest_radial_ms);
            newest = newest.max(ref_time.newest_radial_ms);
            let rain = level2::bin_scan(&scan, Reflectivity, tilt).unwrap();
            let sources = level2::display_ref_rays(&scan, tilt, &rain);
            // Never draw the completed cut before the final radial arrives.
            let end = ref_time.newest_radial_ms;
            let before = level2::observation_time_at(&scan, Reflectivity, tilt, Some(end - 1));
            revisits += usize::from(before.is_some());
            assert!(before.is_none_or(|cut| cut.newest_radial_ms < end));
            let at = level2::observation_time_at(&scan, Reflectivity, tilt, Some(end)).unwrap();
            assert_eq!(at.newest_radial_ms, end);

            // Native reads choose the nearest measured ray within its footprint.
            // Record disagreement with the display bins, including sampling gaps.
            let native = level2::native_gate_sampler(&scan, Reflectivity, tilt, None).unwrap();
            for i in -15..=15 {
                for j in -15..=15 {
                    let lon = f64::from(rain.radar_lon) + f64::from(i) * 0.067;
                    let lat = f64::from(rain.radar_lat) + f64::from(j) * 0.055;
                    let raw = native(lon, lat);
                    let shown = rain.sample_at(lon, lat);
                    if let Some(sample) = raw {
                        assert!((ref_time.oldest_radial_ms..=end)
                            .contains(&sample.collected_at.timestamp_millis()));
                        if let Some(gate) = shown {
                            assert_eq!(gate.gate, sample.gate);
                        }
                        if let Some(file) = &mut export {
                            writeln!(
                                file,
                                "{},{},{},{},{},{}",
                                ref_time.elevation_number,
                                sample.collected_at.timestamp_millis(),
                                sample.azimuth_deg,
                                sample.gate,
                                sample.gate_spacing_km,
                                sample.value.unwrap_or(f32::NAN)
                            )
                            .unwrap();
                        }
                    }
                    let same_ray = raw.zip(shown).is_some_and(|(sample, _)| {
                        let (_, az) = crate::xsection::dist_bearing(
                            rain.radar_lon as f64, rain.radar_lat as f64, lon, lat,
                        );
                        let row = (az.rem_euclid(360.) / 360. * rain.az_bins as f64) as usize;
                        sources[row % rain.az_bins] == Some((
                            sample.collected_at.timestamp_millis(), sample.azimuth_deg,
                        ))
                    });
                    match (raw.and_then(|g| g.value), shown.and_then(|g| g.value)) {
                        (Some(a), Some(b)) => {
                            let delta = (a - b).abs();
                            compared += 1;
                            different_ray += usize::from(!same_ray);
                            max_delta = max_delta.max(delta);
                            if delta > 0.51 {
                                disagreements += 1;
                                same_ray_errors += usize::from(same_ray);
                            }
                        }
                        (Some(_), None) => missing += 1,
                        (None, Some(_)) => native_absent += 1,
                        _ => {}
                    }
                }
            }
            for moment in [CorrelationCoefficient, DifferentialReflectivity] {
                if !level2::shares_reflectivity_cut(&scan, moment, tilt, None) {
                    continue;
                }
                let time = level2::observation_time_at(&scan, moment, tilt, None).unwrap();
                assert_eq!(time.elevation_number, ref_time.elevation_number);
                assert!(
                    time.oldest_radial_ms <= ref_time.newest_radial_ms
                        && time.newest_radial_ms >= ref_time.oldest_radial_ms
                );
                let target = level2::bin_scan(&scan, moment, tilt).unwrap();
                assert_eq!(rain.az_bins, target.az_bins);
                pairs += 1;
            }
            sweeps.push(rain);
        }
        assert!(sweeps.len() >= 2 && pairs >= 2);
        let grid = Grid::new(&sweeps, 3, 150.);
        let sampler = crate::xsection::ColumnSampler::new(&sweeps);
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let mut samples = 0;
        for degree in 0..360 {
            let az = degree as f64 + 0.25;
            let (dx, dy) = az.to_radians().sin_cos();
            for km in 1..=150 {
                let range = km as f64 + 0.07;
                grid.profile(dx * range, dy * range, &mut a);
                sampler.sample(range, az, &mut b);
                assert_eq!(a.len(), b.len());
                for (g, s) in a.iter().zip(&b) {
                    assert!((g.0 - s.0).abs() < 1e-7 && (g.1 - s.1).abs() < 1e-4);
                    samples += 1;
                }
            }
        }
        if let Some(mut file) = export {
            file.flush().unwrap();
        }
        assert!(samples > 0 && compared > 0);
        eprintln!("{different_ray} pairs from different rays, {same_ray_errors} same-ray outliers");
        eprintln!("{revisits} revisited tilt levels, {compared} native pairs, {disagreements} over 0.51 dBZ, max delta {max_delta:.2} dBZ, {missing} native only, {native_absent} binned only");
        eprintln!("{} tilts, {} ms acquisition span, {samples} matching beam samples, {pairs} paired dual-pol cuts",sweeps.len(),newest-oldest);
    }

    #[test]
    fn builds_nonempty_volume_with_echo() {
        let sweeps = vec![sweep(0.5), sweep(1.5), sweep(2.4)];
        let v = build(&sweeps, 64, 24, 120.0, 18.0).unwrap();
        assert_eq!(v.data.len(), 64 * 64 * 24);
        let filled = v.data.iter().filter(|&&b| b >= 2).count();
        assert!(filled > 0, "east-side echo should populate some voxels");
    }

    #[test]
    fn texture_layers_match_independent_north_up_slices() {
        // Exercise skipped gates, tied heights, unsorted tilts and both edges
        // of the cone. Each slice searches the full profile from the start.
        let mut sweeps = [sweep(6.0), sweep(0.5), sweep(2.4), sweep(2.4), sweep(9.9)];
        for (tilt, s) in sweeps.iter_mut().enumerate() {
            for (i, idx) in s.data.iter_mut().enumerate() {
                *idx = ((i * 73 + tilt * 31) % 256) as u8;
            }
        }
        let n = 65;
        let v = build(&sweeps, n, 17, 100.0, 16.0).unwrap();
        for (z, layer) in v.data.chunks_exact(n * n).enumerate() {
            let slice = cappi(&sweeps, z as f32, n, 100.0).unwrap();
            for (j, row) in layer.chunks_exact(n).enumerate() {
                for (i, &voxel) in row.iter().enumerate() {
                    let value = slice.dbz[(n - 1 - j) * n + i];
                    let expected = value.map_or(0, |x| {
                        let t = (x - v.value_min) / (v.value_max - v.value_min);
                        2 + (t.clamp(0.0, 1.0) * 253.0) as u8
                    });
                    assert_eq!(voxel, expected, "cell ({i}, {j}, {z})");
                }
            }
        }
    }

    #[test]
    fn cappi_slices_east_echo_and_respects_row_order() {
        // The synthetic echo sits east (az ~90°) at ~40..60 km, low altitude.
        let sweeps = vec![sweep(0.5), sweep(1.5), sweep(2.4)];
        let c = cappi(&sweeps, 2.0, 128, 120.0).unwrap();
        assert_eq!(c.dbz.len(), 128 * 128);
        let filled = c.dbz.iter().filter(|v| v.is_some()).count();
        assert!(filled > 0, "2 km slice should catch the low echo");
        // Filled cells cluster on the east half (x > 0); the west half stays empty.
        let mid = 128 / 2;
        let mut east_filled = 0;
        let mut west_filled = 0;
        for j in 0..128 {
            for i in 0..128 {
                if c.dbz[i + 128 * j].is_some() {
                    if i > mid {
                        east_filled += 1
                    } else {
                        west_filled += 1
                    }
                }
            }
        }
        assert!(east_filled > 0, "east echo present");
        assert_eq!(west_filled, 0, "west empty");
        // Far above the echo there's nothing.
        let high = cappi(&sweeps, 14.0, 128, 120.0).unwrap();
        assert_eq!(
            high.dbz.iter().filter(|v| v.is_some()).count(),
            0,
            "14 km empty"
        );
    }
}

#[cfg(test)]
mod clip_tests {
    use super::clip_around;

    #[test]
    fn the_slab_brackets_the_storm_and_slides_in_at_the_edge() {
        // Dead center of a 150 km box, 25 km of padding: an eighth of the box either side.
        let c = clip_around(150.0, 0.0, 0.0, 25.0);
        assert!((c[0] - 0.4167).abs() < 1e-3 && (c[1] - 0.5833).abs() < 1e-3);
        // Height is never cropped.
        assert_eq!([c[4], c[5]], [0.0, 1.0]);
        // Hard against the west wall: the window slides inward instead of collapsing.
        let w = clip_around(150.0, -150.0, 0.0, 25.0);
        assert_eq!(w[0], 0.0);
        assert!((w[1] - w[0] - (c[1] - c[0])).abs() < 1e-3);
        // And against the north wall.
        let n = clip_around(150.0, 0.0, 150.0, 25.0);
        assert_eq!(n[3], 1.0);
        assert!((n[3] - n[2] - (c[1] - c[0])).abs() < 1e-3);
    }
}
