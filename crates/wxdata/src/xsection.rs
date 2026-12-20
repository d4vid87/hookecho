//! Vertical cross-sections (RHI-style) sampled from a volume's stacked tilts.
//!
//! Given all elevation tilts of one moment as [`BinnedSweep`]s and a ground line A→B, this
//! reconstructs a distance×height panel: for each column (a point along the line) it samples every
//! tilt's beam that passes overhead — using the 4/3-earth beam-height model — then fills the
//! height axis by interpolating between the bracketing tilt beams.

use crate::level2::BinnedSweep;

const R_EARTH_KM: f64 = 6371.0;
/// Standard-atmosphere effective earth radius (4/3 earth) for beam propagation.
pub const R_EFF_KM: f64 = R_EARTH_KM * 4.0 / 3.0;

/// A reconstructed vertical cross-section. `dbz` is row-major `rows × cols`; row 0 is the top of
/// the panel (highest altitude), column 0 is endpoint A. `None` = no beam coverage.
pub struct CrossSection {
    pub cols: usize,
    pub rows: usize,
    pub max_height_km: f32,
    pub length_km: f64,
    pub dbz: Vec<Option<f32>>,
    /// One 4/3-earth beam-center path per transmitted tilt, indexed by cross-section column.
    pub beam_paths_km: Vec<Vec<Option<f32>>>,
}

impl CrossSection {
    pub fn at(&self, col: usize, row: usize) -> Option<f32> {
        self.dbz.get(row * self.cols + col).copied().flatten()
    }

    /// The slice as a CSV grid: a header of distances (km) along the cut, then one row per height,
    /// top down, the same order the picture is drawn in. Empty cells are gaps in beam coverage,
    /// not zero reflectivity.
    pub fn to_csv(&self) -> String {
        let mut s = String::from("height_km");
        for c in 0..self.cols {
            let km = self.length_km * c as f64 / (self.cols - 1).max(1) as f64;
            s.push_str(&format!(",{km:.2}"));
        }
        s.push('\n');
        for r in 0..self.rows {
            let h = self.max_height_km * (1.0 - r as f32 / (self.rows - 1).max(1) as f32);
            s.push_str(&format!("{h:.2}"));
            for c in 0..self.cols {
                match self.at(c, r) {
                    Some(v) => s.push_str(&format!(",{v:.1}")),
                    None => s.push(','),
                }
            }
            s.push('\n');
        }
        s
    }
}

/// 4/3-earth beam height (km) at slant range `slant_km` and elevation `elev_deg`.
pub fn beam_height_km(slant_km: f64, elev_deg: f64) -> f64 {
    beam_height_from_sin(slant_km, elev_deg.to_radians().sin())
}

/// Same beam geometry when the tilt is constant across an entire grid.
pub(crate) fn beam_height_from_sin(slant_km: f64, sin_elev: f64) -> f64 {
    (slant_km * slant_km + R_EFF_KM * R_EFF_KM + 2.0 * slant_km * R_EFF_KM * sin_elev).sqrt()
        - R_EFF_KM
}

/// Slant range (km) to the point where the `elev_deg` beam passes over a ground range of
/// `ground_km`, under the same 4/3-earth model as [`beam_height_km`].
///
/// This replaces `ground_km / cos(elev)`, which is the flat-earth answer. Under the 4/3-earth
/// model the ground arc subtends an angle at the earth's centre, and the beam climbs away from
/// the surface as it goes; the closed form falls out of the plane triangle formed by the earth's
/// centre, the radar and the target:
///
/// ```text
///     theta = ground_km / R_eff              (angle subtended at the centre)
///     slant = R_eff * sin(theta) / cos(elev + theta)
/// ```
///
/// As `R_eff` grows the angle vanishes and this collapses back to `ground_km / cos(elev)`, which
/// is why the old approximation was good close in and drifted with range.
pub fn slant_from_ground_km(ground_km: f64, elev_deg: f64) -> f64 {
    slant_at_range(ground_km)(elev_deg)
}

/// The ground arc and numerator are shared by every tilt in a column.
pub(crate) fn slant_at_range(ground_km: f64) -> impl Fn(f64) -> f64 {
    let theta = ground_km / R_EFF_KM;
    let numerator = R_EFF_KM * theta.sin();
    move |elev_deg| {
        let denom = (elev_deg.to_radians() + theta).cos();
        if denom.abs() < 1e-9 {
            return ground_km;
        }
        numerator / denom
    }
}

/// Ground range (km) under the beam at slant range `slant_km` — the inverse of
/// [`slant_from_ground_km`], used to check it.
pub fn ground_from_slant_km(slant_km: f64, elev_deg: f64) -> f64 {
    let h = beam_height_km(slant_km, elev_deg);
    let e = elev_deg.to_radians();
    R_EFF_KM
        * (slant_km * e.cos() / (R_EFF_KM + h))
            .clamp(-1.0, 1.0)
            .asin()
}

/// Great-circle distance (km) and initial bearing (deg from north) from `(lon0,lat0)` to `(lon,lat)`.
pub(crate) fn dist_bearing(lon0: f64, lat0: f64, lon: f64, lat: f64) -> (f64, f64) {
    let (p0, p1) = (lat0.to_radians(), lat.to_radians());
    let dl = (lon - lon0).to_radians();
    let a = (p1.sin() * p0.sin()) + (p1.cos() * p0.cos() * dl.cos());
    let dist = R_EARTH_KM * a.clamp(-1.0, 1.0).acos();
    let y = dl.sin() * p1.cos();
    let x = p0.cos() * p1.sin() - p0.sin() * p1.cos() * dl.cos();
    let brg = y.atan2(x).to_degrees().rem_euclid(360.0);
    (dist, brg)
}

/// A tilt's elevation sine is constant across every sampled ground point.
pub(crate) struct ColumnSampler<'a> {
    tilts: Vec<(&'a BinnedSweep, f64)>,
}

impl<'a> ColumnSampler<'a> {
    pub(crate) fn new(sweeps: &'a [BinnedSweep]) -> Self {
        let tilts = sweeps
            .iter()
            .map(|s| (s, (s.elevation_deg as f64).to_radians().sin()))
            .collect();
        Self { tilts }
    }

    /// Sample every tilt's beam passing over one ground point, as `(height_km, value)` sorted by
    /// height. `out` is cleared first so callers can reuse one buffer across a whole grid.
    ///
    /// This is the vertical profile at a point: cross-sections walk it along a line, derived products
    /// ([`crate::derived`]) integrate it over a grid.
    pub(crate) fn sample(&self, ground_km: f64, az: f64, out: &mut Vec<(f64, f32)>) {
        out.clear();
        let slant_for = slant_at_range(ground_km);
        for &(s, sin_elev) in &self.tilts {
            let slant = slant_for(s.elevation_deg as f64);
            let gate = ((slant - s.first_gate_km as f64)
                / s.gate_interval_km.max(f32::EPSILON) as f64)
                .floor();
            if gate < 0.0 || gate as usize >= s.gate_count {
                continue;
            }
            let bin = ((az / 360.0 * s.az_bins as f64) as usize) % s.az_bins;
            let idx = s.data[bin * s.gate_count + gate as usize];
            if idx < 2 {
                continue; // 0/1 = no data / below threshold
            }
            let h = beam_height_from_sin(slant, sin_elev);
            let v = s.value_min + (idx as f32 - 2.0) / 253.0 * (s.value_max - s.value_min);
            out.push((h, v));
        }
        out.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal));
    }
}

/// Build a cross-section along the ground line A→B (both `(lon, lat)`), sampling all `sweeps`.
/// Returns `None` if there are no sweeps.
pub fn build(
    sweeps: &[BinnedSweep],
    a: (f64, f64),
    b: (f64, f64),
    cols: usize,
    rows: usize,
    max_height_km: f32,
) -> Option<CrossSection> {
    let s0 = sweeps.first()?;
    let (rlon, rlat) = (s0.radar_lon as f64, s0.radar_lat as f64);
    let cols = cols.max(2);
    let rows = rows.max(2);
    let length_km = dist_bearing(a.0, a.1, b.0, b.1).0;
    let mut dbz = vec![None; cols * rows];
    let mut beam_paths_km = vec![Vec::with_capacity(cols); sweeps.len()];
    let mut samples: Vec<(f64, f32)> = Vec::with_capacity(sweeps.len());

    let sampler = ColumnSampler::new(sweeps);
    for i in 0..cols {
        let t = i as f64 / (cols - 1) as f64;
        let plon = a.0 + (b.0 - a.0) * t;
        let plat = a.1 + (b.1 - a.1) * t;
        let (ground_km, az) = dist_bearing(rlon, rlat, plon, plat);

        for (path, sweep) in beam_paths_km.iter_mut().zip(sweeps) {
            let slant = slant_from_ground_km(ground_km, sweep.elevation_deg as f64);
            let first = sweep.first_gate_km as f64;
            let last = first + sweep.gate_interval_km as f64 * sweep.gate_count as f64;
            path.push((first..=last).contains(&slant).then(|| {
                beam_height_km(slant, sweep.elevation_deg as f64) as f32
            }));
        }

        // One sample per tilt whose beam reaches this ground range and has data at (az, range).
        sampler.sample(ground_km, az, &mut samples);

        for r in 0..rows {
            let hr = max_height_km as f64 * (1.0 - r as f64 / (rows - 1) as f64); // row 0 = top
            dbz[r * cols + i] = sample_profile(&samples, hr);
        }
    }

    Some(CrossSection {
        cols,
        rows,
        max_height_km,
        length_km,
        dbz,
        beam_paths_km,
    })
}

/// Interpolate the vertical profile at height `hr` (km): linear between the two bracketing tilt
/// beams when the gap is reasonable (< 4 km), nearest within 1.5 km at the panel edges, else None.
pub(crate) fn sample_profile(samples: &[(f64, f32)], hr: f64) -> Option<f32> {
    if samples.is_empty() {
        return None;
    }
    // Below the lowest / above the highest beam: use the nearest if it's close.
    if hr <= samples[0].0 {
        return (samples[0].0 - hr < 1.5).then_some(samples[0].1);
    }
    if hr >= samples[samples.len() - 1].0 {
        let last = samples[samples.len() - 1];
        return (hr - last.0 < 1.5).then_some(last.1);
    }
    // Between two beams: linear interpolate if the vertical gap isn't a huge void.
    for w in samples.windows(2) {
        let (h0, v0) = w[0];
        let (h1, v1) = w[1];
        if hr >= h0 && hr <= h1 {
            // An exact measurement survives even beside a large data gap.
            if hr == h0 { return Some(v0); }
            if hr == h1 { return Some(v1); }
            if h1 - h0 > 4.0 {
                return None;
            }
            let k = ((hr - h0) / (h1 - h0)) as f32;
            return Some(v0 + (v1 - v0) * k);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_grid_matches_the_slice() {
        let xs = CrossSection {
            cols: 2,
            rows: 3,
            max_height_km: 12.0,
            length_km: 40.0,
            dbz: vec![None, Some(5.0), None, None, Some(50.0), None],
            beam_paths_km: Vec::new(),
        };
        let csv = xs.to_csv();
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], "height_km,0.00,40.00");
        assert_eq!(lines[1], "12.00,,5.0", "row 0 is the top of the panel");
        assert_eq!(lines[2], "6.00,,");
        assert_eq!(lines[3], "0.00,50.0,");
    }

    #[test]
    fn beam_rises_with_range_and_elevation() {
        // Higher elevation and longer range both lift the beam.
        assert!(beam_height_km(100.0, 0.5) > beam_height_km(50.0, 0.5));
        assert!(beam_height_km(100.0, 4.0) > beam_height_km(100.0, 0.5));
        // Near the radar at low tilt the beam is near the surface.
        assert!(beam_height_km(10.0, 0.5) < 0.5);
    }

    #[test]
    fn cross_section_retains_each_tilts_beam_path() {
        let sweep = |elevation_deg| BinnedSweep {
            data16: None,
            moment: crate::level2::Moment::Reflectivity,
            az_bins: 360,
            gate_count: 800,
            data: vec![100; 360 * 800],
            first_gate_km: 0.0,
            gate_interval_km: 0.25,
            radar_lat: 35.0,
            radar_lon: -97.0,
            elevation_deg,
            value_min: -32.0,
            value_max: 95.0,
        };
        let xs = build(
            &[sweep(0.5), sweep(1.5)],
            (-97.0, 35.1),
            (-97.0, 36.0),
            20,
            10,
            18.0,
        )
        .unwrap();
        assert_eq!(xs.beam_paths_km.len(), 2);
        assert!(xs.beam_paths_km.iter().all(|path| path.len() == xs.cols));
        assert!(xs.beam_paths_km[1][10].unwrap() > xs.beam_paths_km[0][10].unwrap());
    }

    #[test]
    fn profile_preserves_measured_edges_and_leaves_large_gaps_empty() {
        let beams = [(2., 12.), (8., 22.), (9., 42.)];
        assert_eq!(sample_profile(&beams, 0.5), None);
        assert_eq!(sample_profile(&beams, 4.), None);
        assert_eq!(sample_profile(&beams, 8.), Some(22.));
        assert_eq!(sample_profile(&beams, 10.5), None);
    }

    #[test]
    fn profile_interpolates_between_beams() {
        let s = vec![(1.0, 20.0f32), (3.0, 40.0)];
        assert_eq!(sample_profile(&s, 2.0), Some(30.0)); // midpoint
        assert_eq!(sample_profile(&s, 1.0), Some(20.0));
        assert_eq!(sample_profile(&s, 10.0), None); // far above top beam
    }

    /// The slant/ground conversion has to round-trip, or the cross-section is sampling the wrong
    /// gate and drawing it at the wrong height.
    #[test]
    fn slant_and_ground_range_are_inverses() {
        for elev in [0.5_f64, 1.5, 4.3, 10.0, 19.5] {
            for ground in [1.0_f64, 10.0, 50.0, 100.0, 200.0, 300.0] {
                let slant = slant_from_ground_km(ground, elev);
                let back = ground_from_slant_km(slant, elev);
                assert!(
                    (back - ground).abs() < 0.01,
                    "elev {elev} ground {ground}: round-tripped to {back}"
                );
                // The beam never gets closer than the ground range it covers.
                assert!(slant >= ground - 1e-6, "elev {elev} ground {ground}");
            }
        }
    }

    /// What the flat-earth approximation this replaced actually cost. Close in it was right to
    /// centimetres; at long range it put the sample in the wrong gate.
    #[test]
    fn the_flat_earth_approximation_drifts_with_range() {
        let flat = |g: f64, e: f64| g / e.to_radians().cos();
        assert!((slant_from_ground_km(10.0, 0.5) - flat(10.0, 0.5)).abs() < 0.01);
        // A quarter-kilometre gate is 250 m wide. The error grows with both range and tilt: at
        // 0.5° it stays inside a gate all the way out, but the upper tilts of a VCP walk clear of
        // one — at 4.3° and 230 km the old formula was two gates out, so the cross-section read
        // the wrong gate *and* drew it at the wrong height.
        let err = (slant_from_ground_km(230.0, 4.3) - flat(230.0, 4.3)).abs();
        assert!(
            err > 0.5,
            "expected a multi-gate error at long range, got {err} km"
        );
        // And still under a gate where most interrogation happens.
        assert!((slant_from_ground_km(100.0, 0.5) - flat(100.0, 0.5)).abs() < 0.25);
    }
}
