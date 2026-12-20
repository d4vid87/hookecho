//! Products derived locally from a Level 2 volume: composite reflectivity, VIL, VIL density,
//! echo tops, MEHS/POSH hail.
//!
//! The NWS ships some of these as Level 3 grids (DVL, EET, and per-cell hail attributes in HI),
//! but only for the products and resolutions it chooses to distribute, and only for the current
//! volume. Computing them here from the stacked tilts means they work in any archive replay, at
//! the volume's own resolution, and with thresholds the user can move.
//!
//! Everything integrates the same vertical profile the cross-section panel samples
//! ([`crate::xsection::ColumnSampler`]) over a 0.01° lat/lon grid, matching the grid
//! [`crate::level3::radial_to_field`] projects L3 radials onto.

use crate::level2::BinnedSweep;
use crate::mrms::MrmsField;
use crate::task::for_each_row;
use crate::xsection::{dist_bearing, ColumnSampler};
use chrono::{DateTime, Utc};
use futures_util::future::AbortHandle;

/// Grid spacing of every derived product, in degrees — same as the L3 radial projection.
const RES_DEG: f64 = 0.01;
/// Reflectivity above this contributes nothing more to VIL/SHI: it is hail, not water, and
/// letting it run free turns one bright core into an implausible column of liquid.
const Z_CAP_DBZ: f32 = 56.0;

/// Knobs for [`derive`].
pub struct DerivedOpts {
    /// Reflectivity defining the echo top. 18.5 dBZ is the NWS EET convention.
    pub etop_dbz: f32,
    /// Stamped onto the output fields — the volume's time, so a scrubbed archive frame doesn't
    /// claim to be current.
    pub time: DateTime<Utc>,
    /// Fill the column down from the lowest beam to the surface before integrating, when that
    /// beam is low enough for the extension to be an extrapolation rather than a guess. See
    /// [`FILL_DOWN_CAP_KM`].
    pub extrapolate: bool,
}

impl Default for DerivedOpts {
    fn default() -> Self {
        Self {
            etop_dbz: 18.5,
            time: Utc::now(),
            extrapolate: true,
        }
    }
}

/// The three integrated products, on one shared grid.
pub struct Derived {
    /// Column-maximum reflectivity (dBZ) — the strongest echo anywhere above each point,
    /// rather than what one tilt happens to cut through.
    pub composite: MrmsField,
    /// Vertically integrated liquid, kg/m².
    pub vil: MrmsField,
    /// VIL density, g/m³ (VIL over echo-top height).
    pub vild: MrmsField,
    /// Echo top, kft (matching the L3 EET units the legend already uses).
    pub etop: MrmsField,
}

/// The grid every derived product shares: 0.01° cells covering the volume's range disk.
struct Grid {
    nx: usize,
    ny: usize,
    lon_west: f64,
    lon_east: f64,
    lat_north: f64,
    lat_south: f64,
    lat0: f64,
    lon0: f64,
}

impl Grid {
    fn for_sweeps(sweeps: &[BinnedSweep]) -> Option<Self> {
        let s0 = sweeps.first()?;
        let (lat0, lon0) = (s0.radar_lat as f64, s0.radar_lon as f64);
        // Range disk of the widest sweep; higher tilts are usually shorter.
        let max_range_km = sweeps
            .iter()
            .map(|s| (s.first_gate_km + s.gate_interval_km * s.gate_count as f32) as f64)
            .fold(0.0f64, f64::max);
        if max_range_km <= 0.0 {
            return None;
        }
        let coslat = lat0.to_radians().cos().max(0.05);
        let dlat = max_range_km / 111.0;
        let dlon = max_range_km / (111.0 * coslat);
        Some(Self {
            nx: ((2.0 * dlon / RES_DEG).ceil() as usize).max(1),
            ny: ((2.0 * dlat / RES_DEG).ceil() as usize).max(1),
            lon_west: lon0 - dlon,
            lon_east: lon0 + dlon,
            lat_north: lat0 + dlat,
            lat_south: lat0 - dlat,
            lat0,
            lon0,
        })
    }

    /// Ground range (km) and azimuth (deg from north) of cell `(gx, gy)`.
    fn ground_az(&self, gx: usize, gy: usize) -> (f64, f64) {
        let lat = self.lat_north - (gy as f64 + 0.5) * RES_DEG;
        let lon = self.lon_west + (gx as f64 + 0.5) * RES_DEG;
        dist_bearing(self.lon0, self.lat0, lon, lat)
    }

    fn field(&self, values: Vec<f32>, time: DateTime<Utc>) -> MrmsField {
        MrmsField {
            values,
            nx: self.nx,
            ny: self.ny,
            lon_west: self.lon_west,
            lon_east: self.lon_east,
            lat_north: self.lat_north,
            lat_south: self.lat_south,
            time,
        }
    }
}

/// How high the lowest beam may sit and still have its value carried down to the surface.
/// Under this height the beam is close enough that the air beneath it is the same air; above it,
/// at a 0.5° tilt roughly 200 km out, the layer being invented is most of the column and the
/// value carried into it is a guess dressed as a measurement.
const FILL_DOWN_CAP_KM: f64 = 2.0;

/// dBZ → linear reflectivity factor Z (mm⁶/m³), capped at [`Z_CAP_DBZ`].
fn z_linear(dbz: f32) -> f64 {
    10f64.powf(dbz.min(Z_CAP_DBZ) as f64 / 10.0)
}

/// VIL (kg/m²) of one vertical profile: Σ 3.44×10⁻⁶ · Z̄^(4/7) · Δh, over the layers between
/// consecutive beams.
///
/// The profile is taken as given: this integrates between the samples it is handed and does not
/// invent layers at either end. The layer below the lowest beam is handled by the caller, which
/// knows how high that beam actually is (see [`FILL_DOWN_CAP_KM`]); nothing is added above the
/// highest beam, because a storm's top is the one place the classic definition is right — there
/// is no water up there to integrate.
fn vil_of(samples: &[(f64, f32)]) -> f32 {
    let mut vil = 0.0;
    // The upper beam is the next layer's lower beam. Reuse its exponential
    // while consecutive layers contribute, including surface extrapolation.
    let mut previous_z = None;
    for w in samples.windows(2) {
        let (h0, v0) = w[0];
        let (h1, v1) = w[1];
        let dh_m = (h1 - h0) * 1000.0;
        if dh_m <= 0.0 {
            previous_z = None;
            continue;
        }
        let z0 = previous_z.unwrap_or_else(|| z_linear(v0));
        let z1 = z_linear(v1);
        previous_z = Some(z1);
        let z_mean = (z0 + z1) / 2.0;
        vil += 3.44e-6 * z_mean.powf(4.0 / 7.0) * dh_m;
    }
    vil as f32
}

/// Echo-top height (km) at `thresh` dBZ: the highest beam at or above the threshold, extended
/// upward toward the first beam below it.
fn etop_of(samples: &[(f64, f32)], thresh: f32) -> Option<f64> {
    let top = samples.iter().rposition(|&(_, v)| v >= thresh)?;
    let (h_top, v_top) = samples[top];
    match samples.get(top + 1) {
        Some(&(h_hi, v_hi)) if v_top > v_hi => {
            let k = ((v_top - thresh) / (v_top - v_hi)) as f64;
            Some(h_top + (h_hi - h_top) * k.clamp(0.0, 1.0))
        }
        _ => Some(h_top),
    }
}

/// Compute VIL, VIL density and echo tops from every reflectivity tilt of one volume.
///
/// `sweeps` must all be the same moment (reflectivity) — pass `Volume::reflectivity_tilts()`.
/// Returns `None` when there is nothing to integrate.
pub fn derive(sweeps: &[BinnedSweep], opts: &DerivedOpts) -> Option<Derived> {
    derive_cancellable(sweeps, opts, None)
}

/// Stop between grid rows when playback supersedes the volume. Never publish a partial grid.
pub fn derive_cancellable(sweeps: &[BinnedSweep], opts: &DerivedOpts, job: Option<&AbortHandle>) -> Option<Derived> {
    if job.is_some_and(AbortHandle::is_aborted) { return None; }
    let g = Grid::for_sweeps(sweeps)?;
    let n = g.nx * g.ny;
    let (mut vil, mut vild, mut etop) = (vec![f32::NAN; n], vec![f32::NAN; n], vec![f32::NAN; n]);
    let mut composite = vec![f32::NAN; n];
    let rows = vil
        .chunks_exact_mut(g.nx)
        .zip(vild.chunks_exact_mut(g.nx))
        .zip(etop.chunks_exact_mut(g.nx))
        .zip(composite.chunks_exact_mut(g.nx));
    let sampler = ColumnSampler::new(sweeps);
    for_each_row(rows, |(gy, (((vil, vild), etop), composite))| {
        if job.is_some_and(AbortHandle::is_aborted) { return; }
        let mut samples = Vec::with_capacity(sweeps.len() + 1);
        for gx in 0..g.nx {
            let (ground_km, az) = g.ground_az(gx, gy);
            sampler.sample(ground_km, az, &mut samples);
            // Composite is a maximum, not an integral, so unlike VIL and echo tops it means
            // something from a single sample — it is taken before the two-sample guard.
            if let Some(max) = samples
                .iter()
                .map(|(_, dbz)| *dbz)
                .fold(None, |acc: Option<f32>, d| {
                    Some(acc.map_or(d, |a| a.max(d)))
                })
            {
                composite[gx] = max;
            }
            if samples.len() < 2 {
                continue;
            }
            // The beam leaves the radar at an angle, so every column more than a few kilometres
            // out has its lowest sample somewhere above the ground, and the classic VIL simply
            // discards that layer. Near the radar that is throwing away the wettest part of the
            // column. Carry the lowest observed value down to the surface — but only while the
            // beam is low enough that the air below it is the same air.
            if opts.extrapolate {
                if let Some(&(h_lowest, v_lowest)) = samples.first() {
                    if h_lowest > 0.0 && h_lowest <= FILL_DOWN_CAP_KM {
                        samples.insert(0, (0.0, v_lowest));
                    }
                }
            }
            let v = vil_of(&samples);
            if v > 0.0 {
                vil[gx] = v;
            }
            if let Some(top_km) = etop_of(&samples, opts.etop_dbz) {
                etop[gx] = (top_km * 3.280_84) as f32; // kft
                if v > 0.0 && top_km > 0.1 {
                    vild[gx] = v / top_km as f32; // kg/m² over km = g/m³
                }
            }
        }
    });

    if job.is_some_and(AbortHandle::is_aborted) { return None; }
    Some(Derived {
        composite: g.field(composite, opts.time),
        vil: g.field(vil, opts.time),
        vild: g.field(vild, opts.time),
        etop: g.field(etop, opts.time),
    })
}

/// Hail kinetic energy flux Ė (J m⁻² s⁻¹) at reflectivity `dbz` — Witt et al. (1998) eq. 2, with
/// the weighting that ramps 40→50 dBZ from "all rain" to "all hail".
fn hail_energy(dbz: f32) -> f64 {
    let w = ((dbz - 40.0) / 10.0).clamp(0.0, 1.0) as f64;
    5e-6 * 10f64.powf(0.084 * dbz.min(Z_CAP_DBZ) as f64) * w
}

/// Severe Hail Index (J m⁻¹ s⁻¹) of one profile: the hail energy integrated from the melting
/// level up, weighted toward the −20 °C level where large hail grows.
///
/// `h0_km`/`hm20_km` are heights above the radar, matching the profile's beam heights.
fn shi_of(samples: &[(f64, f32)], h0_km: f64, hm20_km: f64) -> f64 {
    let span = (hm20_km - h0_km).max(0.1);
    let mut shi = 0.0;
    let mut previous_energy = None;
    for w in samples.windows(2) {
        let (h0, v0) = w[0];
        let (h1, v1) = w[1];
        let dh_m = (h1 - h0) * 1000.0;
        if dh_m <= 0.0 {
            previous_energy = None;
            continue;
        }
        let h_mid = (h0 + h1) / 2.0;
        let wt = ((h_mid - h0_km) / span).clamp(0.0, 1.0);
        if wt <= 0.0 {
            previous_energy = None;
            continue;
        }
        let e0 = previous_energy.unwrap_or_else(|| hail_energy(v0));
        let e1 = hail_energy(v1);
        previous_energy = Some(e1);
        let e = (e0 + e1) / 2.0;
        shi += 0.1 * wt * e * dh_m;
    }
    shi
}

/// The two hail grids: maximum expected hail size (mm) and the probability of severe hail (%).
pub struct Hail {
    /// Maximum Expected Hail Size, mm — the same units the MRMS MESH layer is drawn in.
    pub mehs: MrmsField,
    /// Probability of Severe Hail (≥ 19 mm), percent.
    pub posh: MrmsField,
}

/// MEHS/POSH grids from the volume, per Witt et al. (1998).
///
/// `h0_m` and `hm20_m` are the 0 °C and −20 °C level heights **above the radar**, in metres —
/// the app takes them from the HRRR `HGT:0C isotherm` and `HGT:253 K level` fields so nobody has
/// to hand-enter a freezing level the way GR2Analyst makes you.
pub fn hail(sweeps: &[BinnedSweep], h0_m: f64, hm20_m: f64, opts: &DerivedOpts) -> Option<Hail> {
    hail_cancellable(sweeps, h0_m, hm20_m, opts, None)
}

/// Like [`hail`], with the same per-row cancellation as [`derive_cancellable`].
pub fn hail_cancellable(
    sweeps: &[BinnedSweep], h0_m: f64, hm20_m: f64, opts: &DerivedOpts, job: Option<&AbortHandle>,
) -> Option<Hail> {
    if job.is_some_and(AbortHandle::is_aborted) { return None; }
    let g = Grid::for_sweeps(sweeps)?;
    let (h0_km, hm20_km) = (h0_m / 1000.0, hm20_m / 1000.0);
    // Witt's warning threshold: the SHI that means "severe hail is as likely as not here".
    let wt = (57.5 * h0_km - 121.0).max(1.0);
    let n = g.nx * g.ny;
    let (mut mehs, mut posh) = (vec![f32::NAN; n], vec![f32::NAN; n]);
    let rows = mehs.chunks_exact_mut(g.nx).zip(posh.chunks_exact_mut(g.nx));
    let sampler = ColumnSampler::new(sweeps);
    for_each_row(rows, |(gy, (mehs, posh))| {
        if job.is_some_and(AbortHandle::is_aborted) { return; }
        let mut samples = Vec::with_capacity(sweeps.len());
        for gx in 0..g.nx {
            let (ground_km, az) = g.ground_az(gx, gy);
            sampler.sample(ground_km, az, &mut samples);
            if samples.len() < 2 {
                continue;
            }
            let shi = shi_of(&samples, h0_km, hm20_km);
            if shi <= 0.0 {
                continue;
            }
            mehs[gx] = (2.54 * shi.sqrt()) as f32;
            posh[gx] = ((29.0 * (shi / wt).ln() + 50.0).clamp(0.0, 100.0)) as f32;
        }
    });

    if job.is_some_and(AbortHandle::is_aborted) { return None; }
    Some(Hail {
        mehs: g.field(mehs, opts.time),
        posh: g.field(posh, opts.time),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level2::Moment;

    /// A uniform column of `dbz` between the tilt beams, sampled straight over the radar's
    /// azimuth ring at `ground_km`.
    fn uniform_sweeps(dbz: f32, elevs: &[f32]) -> Vec<BinnedSweep> {
        elevs
            .iter()
            .map(|&e| BinnedSweep {
            data16: None,
                moment: Moment::Reflectivity,
                az_bins: 360,
                gate_count: 200,
                data: vec![((dbz + 32.0) / 127.0 * 253.0 + 2.0) as u8; 360 * 200],
                first_gate_km: 0.0,
                gate_interval_km: 1.0,
                radar_lat: 35.0,
                radar_lon: -97.0,
                elevation_deg: e,
                value_min: -32.0,
                value_max: 95.0,
            })
            .collect()
    }

    #[test]
    fn cancelled_products_do_not_publish_grids() {
        let (job, _) = AbortHandle::new_pair();
        let sweeps = uniform_sweeps(50.0, &[0.5, 1.5, 2.5]);
        let opts = DerivedOpts::default();
        assert!(derive_cancellable(&sweeps, &opts, Some(&job)).is_some());
        assert!(hail_cancellable(&sweeps, 3000.0, 6400.0, &opts, Some(&job)).is_some());
        job.abort();
        assert!(derive_cancellable(&sweeps, &opts, Some(&job)).is_none());
        assert!(hail_cancellable(&sweeps, 3000.0, 6400.0, &opts, Some(&job)).is_none());
    }

    fn profile(sweeps: &[BinnedSweep], ground_km: f64) -> Vec<(f64, f32)> {
        let mut s = Vec::new();
        ColumnSampler::new(sweeps).sample(ground_km, 0.0, &mut s);
        s
    }

    /// Filling down adds the layer between the lowest beam and the ground, so VIL near the radar
    /// has to come out larger — and only near the radar, where the cap allows it.
    #[test]
    fn filling_down_adds_liquid_only_under_a_low_beam() {
        let sweeps = uniform_sweeps(45.0, &[0.5, 1.5, 2.4, 3.4, 4.3, 6.0, 9.9]);
        let on = derive(&sweeps, &DerivedOpts::default()).expect("grid");
        let off = derive(
            &sweeps,
            &DerivedOpts {
                extrapolate: false,
                ..Default::default()
            },
        )
        .expect("grid");
        let pairs: Vec<(f32, f32)> = on
            .vil
            .values
            .iter()
            .zip(&off.vil.values)
            .filter(|(a, b)| a.is_finite() && b.is_finite())
            .map(|(a, b)| (*a, *b))
            .collect();
        assert!(!pairs.is_empty(), "some column integrated");
        assert!(
            pairs.iter().all(|(a, b)| a >= b),
            "filling down never removes liquid"
        );
        assert!(
            pairs.iter().any(|(a, b)| *a > b + 0.01),
            "some column near the radar gained its surface layer"
        );
    }

    #[test]
    fn vil_matches_the_analytic_integral() {
        let sweeps = uniform_sweeps(46.0, &[0.5, 1.5, 2.4, 3.4, 4.3, 6.0, 9.9, 14.6, 19.5]);
        let s = profile(&sweeps, 30.0);
        assert!(s.len() >= 8, "all tilts reach 30 km");
        let depth_m = (s[s.len() - 1].0 - s[0].0) * 1000.0;
        // Uniform Z: the sum collapses to one slab over the sampled depth.
        let expect = 3.44e-6 * z_linear(s[0].1).powf(4.0 / 7.0) * depth_m;
        let got = vil_of(&s) as f64;
        assert!(
            (got - expect).abs() / expect < 1e-3,
            "vil {got} vs analytic {expect}"
        );
    }

    #[test]
    fn reflectivity_is_capped_at_the_hail_ceiling() {
        let hot = vec![(1.0, 70.0f32), (5.0, 70.0)];
        let capped = vec![(1.0, Z_CAP_DBZ), (5.0, Z_CAP_DBZ)];
        assert_eq!(vil_of(&hot), vil_of(&capped));
    }

    #[test]
    fn echo_top_respects_the_threshold() {
        let s = vec![(1.0, 40.0f32), (5.0, 30.0), (9.0, 10.0)];
        // 30 dBZ lands exactly on the 5 km beam.
        assert!((etop_of(&s, 30.0).unwrap() - 5.0).abs() < 1e-6);
        // 20 dBZ interpolates between the 5 km and 9 km beams.
        let t = etop_of(&s, 20.0).unwrap();
        assert!(t > 5.0 && t < 9.0, "interpolated top {t}");
        // Nothing in the column reaches 60 dBZ.
        assert!(etop_of(&s, 60.0).is_none());
    }

    #[test]
    fn derive_fills_the_grid_and_leaves_gaps_nan() {
        let sweeps = uniform_sweeps(45.0, &[0.5, 2.4, 6.0]);
        let d = derive(&sweeps, &DerivedOpts::default()).unwrap();
        assert_eq!(d.vil.nx * d.vil.ny, d.etop.values.len());
        let sample = |f: &MrmsField, lon: f64, lat: f64| {
            let gx = (((lon - f.lon_west) / RES_DEG) as usize).min(f.nx - 1);
            let gy = (((f.lat_north - lat) / RES_DEG) as usize).min(f.ny - 1);
            f.values[gy * f.nx + gx]
        };
        // 0.3° north of the radar (~33 km) is inside every sweep.
        assert!(sample(&d.vil, -97.0, 35.3) > 0.0);
        assert!(sample(&d.etop, -97.0, 35.3) > 0.0);
        assert!(sample(&d.vild, -97.0, 35.3) > 0.0);
        assert!(sample(&d.composite, -97.0, 35.3) > 0.0);
        // The grid corner is past the 200 km range disk.
        assert!(sample(&d.vil, d.lon_west_corner(), d.lat_north_corner()).is_nan());
        assert!(sample(&d.composite, d.lon_west_corner(), d.lat_north_corner()).is_nan());
    }

    /// Composite is the column maximum, so it must equal the strongest tilt over that point —
    /// never the tilt the display happens to be sitting on.
    #[test]
    fn composite_takes_the_strongest_tilt_in_the_column() {
        // Three tilts, and the middle one is the hot one.
        let mut sweeps = uniform_sweeps(20.0, &[0.5]);
        sweeps.extend(uniform_sweeps(58.0, &[2.4]));
        sweeps.extend(uniform_sweeps(35.0, &[6.0]));
        let d = derive(&sweeps, &DerivedOpts::default()).unwrap();
        let gx = ((-97.0 - d.composite.lon_west) / RES_DEG) as usize;
        let gy = ((d.composite.lat_north - 35.3) / RES_DEG) as usize;
        let v = d.composite.values[gy * d.composite.nx + gx];
        // Quantization through the u8 band costs a fraction of a dBZ.
        assert!(
            (v - 58.0).abs() < 0.6,
            "column max read {v}, wanted the 58 dBZ tilt"
        );
    }

    #[test]
    fn a_tied_height_starts_the_next_layer_with_its_own_beam() {
        let samples = [(2.0, 42.0), (3.0, 45.0), (3.0, 55.0), (4.0, 51.0)];
        let liquid = |a, b| 3.44e-6 * ((z_linear(a) + z_linear(b)) / 2.0).powf(4.0 / 7.0) * 1000.0;
        assert_eq!(
            vil_of(&samples),
            (liquid(42.0, 45.0) + liquid(55.0, 51.0)) as f32
        );
        assert_eq!(
            shi_of(&samples, 1.0, 5.0),
            shi_of(&samples[..2], 1.0, 5.0) + shi_of(&samples[2..], 1.0, 5.0)
        );
    }

    #[test]
    fn hail_energy_ignores_rain_and_saturates_at_hail() {
        assert_eq!(hail_energy(35.0), 0.0, "35 dBZ is rain");
        assert!(hail_energy(45.0) > 0.0 && hail_energy(45.0) < hail_energy(50.0));
        // Above the cap the weighting is 1 and Z is pinned, so the flux stops climbing.
        assert_eq!(hail_energy(60.0), hail_energy(Z_CAP_DBZ));
    }

    #[test]
    fn posh_is_fifty_percent_at_the_warning_threshold() {
        // 3 km melting level → WT = 57.5*3 - 121 = 51.5 J/m/s.
        let (h0_km, wt) = (3.0, 57.5 * 3.0 - 121.0);
        // A deep 60 dBZ column above the melting level clears that threshold comfortably.
        let s: Vec<(f64, f32)> = (0..12).map(|i| (i as f64, 60.0f32)).collect();
        let shi = shi_of(&s, h0_km, 6.0);
        assert!(shi > wt, "shi {shi} vs threshold {wt}");
        let posh = 29.0 * (shi / wt).ln() + 50.0;
        assert!(posh > 50.0 && posh <= 100.0, "posh {posh}");
        // The definition itself: SHI == WT is exactly 50%.
        assert!((29.0f64 * (wt / wt).ln() + 50.0 - 50.0).abs() < 1e-9);
    }

    #[test]
    fn hail_grows_with_a_deeper_hail_column() {
        let shallow = shi_of(&[(3.0, 60.0f32), (5.0, 60.0)], 3.0, 6.0);
        let deep = shi_of(&[(3.0, 60.0f32), (9.0, 60.0)], 3.0, 6.0);
        assert!(deep > shallow);
        // MEHS spot value: SHI = 100 → 2.54*10 = 25.4 mm.
        assert!((2.54 * 100f64.sqrt() - 25.4).abs() < 1e-9);
        // Nothing below the melting level counts.
        assert_eq!(shi_of(&[(0.0, 60.0f32), (2.0, 60.0)], 3.0, 6.0), 0.0);
    }

    #[test]
    fn hail_fills_a_grid() {
        let sweeps = uniform_sweeps(58.0, &[0.5, 2.4, 6.0, 12.0]);
        let h = hail(&sweeps, 3000.0, 6000.0, &DerivedOpts::default()).unwrap();
        let sample = |f: &MrmsField, lon: f64, lat: f64| {
            let gx = (((lon - f.lon_west) / RES_DEG) as usize).min(f.nx - 1);
            let gy = (((f.lat_north - lat) / RES_DEG) as usize).min(f.ny - 1);
            f.values[gy * f.nx + gx]
        };
        // 0.5° north (~55 km) puts the upper tilts above the melting level.
        assert!(sample(&h.mehs, -97.0, 35.5) > 0.0);
        assert!(sample(&h.posh, -97.0, 35.5) > 0.0);
    }

    impl Derived {
        fn lon_west_corner(&self) -> f64 {
            self.vil.lon_west + 0.005
        }
        fn lat_north_corner(&self) -> f64 {
            self.vil.lat_north - 0.005
        }
    }
}
