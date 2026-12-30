//! Experimental NEXRAD Level II REF columns from transmitted rays. No display
//! binning, interpolation, fabricated vertical support, or palette quantization.
use crate::{
    level2::{Moment, Scan},
    xsection,
};
use nexrad_model::data::{DataMoment, MomentValue, Radial, Sweep};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beam {
    pub cut: u8,
    pub collected_ms: i64,
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    pub gate: usize,
    pub slant_km: f64,
    /// Modeled height above radar at slant_km. For a point query this is the
    /// queried position on the beam. For a peak this is the actual gate center.
    pub height_km: f64,
    pub reflectivity: MomentValue,
}

/// Sector lists only accelerate lookup. All overlapping candidates compete at
/// the exact bearing, including rays spanning the 359/0 boundary.
struct Cut<'a> {
    number: u8,
    rays: Vec<&'a Radial>,
    sectors: Vec<Vec<&'a Radial>>,
}

fn gate_index(slant: f64, center: f64, spacing: f64, count: u16) -> Option<usize> {
    // ROC ICD 2620002T, XVII-B. Range is to the first gate center.
    // Assign a shared edge to the more distant gate.
    let index = ((slant - center) / spacing + 0.5).floor();
    (spacing > 0. && slant >= 0. && (0.0..f64::from(count)).contains(&index))
        .then_some(index as usize)
}

impl<'a> Cut<'a> {
    #[cfg(test)]
    fn new(sweep: &'a Sweep, start_ms: i64, end_ms: i64) -> Self {
        Self::for_product(sweep, start_ms, end_ms, Moment::Reflectivity)
    }

    fn for_product(sweep: &'a Sweep, start_ms: i64, end_ms: i64, moment: Moment) -> Self {
        let number = sweep.elevation_number();
        let mut rays = Vec::new();
        let mut sectors = vec![Vec::new(); 360];
        for ray in sweep.radials() {
            let az = f64::from(ray.azimuth_angle_degrees());
            let width = f64::from(ray.azimuth_spacing_degrees());
            let el = ray.elevation_angle_degrees();
            if ray.elevation_number() != number
                || !(start_ms..=end_ms).contains(&ray.collection_timestamp())
                || moment.select(ray).is_none()
                || !(0.0..=360.0).contains(&az)
                || !(-90.0..90.0).contains(&el)
                || !matches!(width, 0.5 | 1.0)
            {
                continue;
            }
            rays.push(ray);
            let first = (az - width / 2.).floor() as i32;
            let last = (az + width / 2.).floor() as i32;
            for sector in first..=last {
                sectors[sector.rem_euclid(360) as usize].push(ray);
            }
        }
        Self {
            number,
            rays,
            sectors,
        }
    }

    // If two rays are equally close, select the earlier timestamp.
    fn ray(&self, az: f64) -> Option<&'a Radial> {
        let az = az.rem_euclid(360.);
        if !az.is_finite() {
            return None;
        }
        let delta = |r: &Radial| {
            ((f64::from(r.azimuth_angle_degrees()) - az + 180.).rem_euclid(360.) - 180.).abs()
        };
        self.sectors[az as usize % 360]
            .iter()
            .copied()
            .filter(|r| delta(r) <= f64::from(r.azimuth_spacing_degrees()) * 0.5)
            .min_by(|a, b| {
                delta(a)
                    .total_cmp(&delta(b))
                    .then_with(|| a.collection_timestamp().cmp(&b.collection_timestamp()))
            })
    }

    fn sample(&self, distance: f64, bearing: f64) -> Option<Beam> {
        let ray = self.ray(bearing)?;
        let data = ray.reflectivity()?;
        let elevation = f64::from(ray.elevation_angle_degrees());
        let slant = xsection::slant_from_ground_km(distance, elevation);
        let gate = gate_index(
            slant,
            data.first_gate_range_km(),
            data.gate_interval_km(),
            data.gate_count(),
        )?;
        Some(Beam {
            cut: self.number,
            collected_ms: ray.collection_timestamp(),
            azimuth_deg: ray.azimuth_angle_degrees(),
            elevation_deg: ray.elevation_angle_degrees(),
            gate,
            slant_km: slant,
            height_km: xsection::beam_height_km(slant, elevation),
            reflectivity: data.iter().nth(gate)?,
        })
    }
}

/// One acquisition window. Callers supply its actual lower bound to exclude
/// retained sectors from an earlier volume, even with the same cut number.
pub struct NativeVolume<'a> {
    lon: f64,
    lat: f64,
    cuts: Vec<Cut<'a>>,
}

impl<'a> NativeVolume<'a> {
    pub fn new(scan: &'a Scan, start_ms: i64, end_ms: i64) -> Option<Self> {
        Self::for_product(scan, start_ms, end_ms, Moment::Reflectivity, false)
    }

    fn for_product(
        scan: &'a Scan,
        start_ms: i64,
        end_ms: i64,
        moment: Moment,
        legacy: bool,
    ) -> Option<Self> {
        if start_ms > end_ms {
            return None;
        }
        let site = scan.site()?;
        // A small difference in measured angles can separate two repeats of
        // one planned elevation or merge distinct low cuts. Group by the
        // transmitted VCP angle. A missing plan is unsupported in this audit.
        use nexrad_model::data::WaveformType::{Unknown, CDW, CDWO};
        let plan = scan.coverage_pattern().elevation_cuts();
        let mut eligible = Vec::new();
        for sweep in scan.sweeps() {
            let n = sweep.elevation_number();
            // WSR-88D Archive II message 1 has no transmitted VCP table.
            // Retain each actual sweep independently, including split cuts.
            if legacy && plan.is_empty() {
                eligible.push((f64::from(n), false, 0, sweep));
                continue;
            }
            let entry = plan.get(usize::from(n.checked_sub(1)?))?;
            let angle = entry.elevation_angle_degrees();
            if !angle.is_finite() || entry.waveform_type() == Unknown {
                return None;
            }
            let Some(last) = sweep
                .radials()
                .iter()
                .filter(|r| {
                    r.elevation_number() == n
                        && moment.select(r).is_some()
                        && (start_ms..=end_ms).contains(&r.collection_timestamp())
                })
                .map(|r| r.collection_timestamp())
                .max()
            else {
                continue;
            };
            // Prefer the longer-range surveillance member of a split cut.
            // At Doppler-only tilts keep the newest available REF.
            let doppler = matches!(entry.waveform_type(), CDW | CDWO);
            let prefer_doppler = matches!(moment, Moment::Velocity | Moment::SpectrumWidth);
            eligible.push((angle, doppler != prefer_doppler, last, sweep));
        }
        eligible.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(b.2.cmp(&a.2)));
        eligible.dedup_by(|a, b| a.0 == b.0);
        let cuts: Vec<_> = eligible
            .into_iter()
            .map(|(_, _, _, s)| Cut::for_product(s, start_ms, end_ms, moment))
            .filter(|cut| !cut.rays.is_empty())
            .collect();
        (!cuts.is_empty()).then_some(Self {
            lon: site.longitude().into(),
            lat: site.latitude().into(),
            cuts,
        })
    }

    /// Selected cuts only, including each cut's actual acquisition interval.
    pub fn acquisition(&self) -> impl Iterator<Item = (u8, i64, i64)> + '_ {
        self.cuts.iter().filter_map(|c| {
            let times = c.rays.iter().map(|r| r.collection_timestamp());
            Some((c.number, times.clone().min()?, times.max()?))
        })
    }

    /// Local east/north offsets on a radar-centered azimuthal equidistant plane.
    pub fn column_xy(
        &self,
        east_km: f64,
        north_km: f64,
    ) -> impl Iterator<Item = (u8, Option<Beam>)> + '_ {
        self.polar_column(
            east_km.hypot(north_km),
            east_km.atan2(north_km).to_degrees(),
        )
    }

    /// One slot per selected REF cut, preserving gaps. Collection order and
    /// elevation order can differ, so each slot carries its own time and angle.
    pub fn column(&self, lon: f64, lat: f64) -> impl Iterator<Item = (u8, Option<Beam>)> + '_ {
        let (range, bearing) = xsection::dist_bearing(self.lon, self.lat, lon, lat);
        let valid = (-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat);
        self.polar_column(if valid { range } else { f64::NAN }, bearing)
    }

    fn polar_column(
        &self,
        range: f64,
        bearing: f64,
    ) -> impl Iterator<Item = (u8, Option<Beam>)> + '_ {
        let valid = range.is_finite() && range > 0. && bearing.is_finite();
        self.cuts.iter().map(move |cut| {
            (
                cut.number,
                if valid {
                    cut.sample(range, bearing)
                } else {
                    None
                },
            )
        })
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Aggregation {
    /// Sample a vertical column at each node and keep the nearest measured
    /// height within half a grid interval. No gap interpolation.
    Point,
    /// Strongest finite gate center in the cell, with its source metadata.
    Peak,
}

// Peak cells can share ray metadata. Store the unquantized winner and two
// indices. Nonzero ray IDs leave a niche for empty cells, even on a phone.
#[derive(Clone, Copy)]
struct Winner {
    ray: std::num::NonZeroU16,
    gate: u16,
    dbz: f32,
}

// Rank only for aggregation. Preserve the signed native value and source gate.
fn stronger(moment: Moment, value: f32, previous: f32) -> bool {
    match moment {
        Moment::Velocity => value.abs() > previous.abs(),
        Moment::CorrelationCoefficient => value < previous,
        _ => value > previous,
    }
}

struct Source {
    cut: u8,
    collected_ms: i64,
    azimuth_deg: f32,
    elevation_deg: f32,
    first: f64,
    spacing: f64,
}

impl Source {
    fn beam(&self, w: Winner) -> Beam {
        let slant_km = self.first + f64::from(w.gate) * self.spacing;
        Beam {
            cut: self.cut,
            collected_ms: self.collected_ms,
            azimuth_deg: self.azimuth_deg,
            elevation_deg: self.elevation_deg,
            gate: usize::from(w.gate),
            slant_km,
            height_km: xsection::beam_height_km(slant_km, self.elevation_deg.into()),
            reflectivity: MomentValue::Value(w.dbz),
        }
    }
}

enum Samples {
    Point(Vec<Option<Beam>>),
    Peak {
        winners: Vec<Option<Winner>>,
        sources: Vec<Source>,
    },
}

pub struct MeasuredGrid {
    pub n: usize,
    pub nz: usize,
    pub half_km: f64,
    pub top_km: f64,
    samples: Samples,
}

impl NativeVolume<'_> {
    /// Aggregate all finite measured gate centers, retaining the strongest
    /// return in each cell. This represents a box maximum, not a point reading.
    /// The original ray, gate, range, height and time remain inspectable.
    pub fn peak_grid(
        &self,
        n: usize,
        nz: usize,
        half_km: f64,
        top_km: f64,
    ) -> Option<MeasuredGrid> {
        self.peak_window([0., 0.], n, nz, half_km, top_km)
    }

    /// Crop in physical radar-relative coordinates before aggregating. This
    /// keeps the smaller grid at high resolution without allocating the rest.
    pub fn peak_window(
        &self,
        center_km: [f64; 2],
        n: usize,
        nz: usize,
        half_km: f64,
        top_km: f64,
    ) -> Option<MeasuredGrid> {
        self.product_window(center_km, n, nz, half_km, top_km, Moment::Reflectivity)
    }

    fn product_window(
        &self,
        center_km: [f64; 2],
        n: usize,
        nz: usize,
        half_km: f64,
        top_km: f64,
        moment: Moment,
    ) -> Option<MeasuredGrid> {
        if !center_km.iter().all(|v| v.is_finite()) {
            return None;
        }
        let mut winners: Vec<Option<Winner>> = empty_cells(n, nz, half_km, top_km)?;
        let mut sources = Vec::new();
        let count = self.cuts.iter().map(|c| c.rays.len()).sum::<usize>();
        u16::try_from(count).ok()?;
        sources.try_reserve_exact(count).ok()?;
        let horizontal = |km: f64| ((km / half_km + 1.) * 0.5 * (n - 1) as f64).round() as usize;
        for cut in &self.cuts {
            for &ray in &cut.rays {
                let data = moment.select(ray)?;
                let first = data.first_gate_range_km();
                let spacing = data.gate_interval_km();
                if !(first.is_finite() && spacing.is_finite() && spacing > 0.) {
                    return None;
                }
                let elevation_deg = ray.elevation_angle_degrees();
                let el = f64::from(elevation_deg);
                let azimuth_deg = ray.azimuth_angle_degrees();
                let (east, north) = f64::from(azimuth_deg).to_radians().sin_cos();
                sources.push(Source {
                    cut: cut.number,
                    collected_ms: ray.collection_timestamp(),
                    azimuth_deg,
                    elevation_deg,
                    first,
                    spacing,
                });
                let id = std::num::NonZeroU16::try_from(sources.len() as u16).ok()?;
                // Align the quality mask by physical range rather than assuming
                // the three moments have identical first gates and spacings.
                let dual = matches!(
                    moment,
                    Moment::DifferentialReflectivity | Moment::SpecificDifferentialPhase
                );
                let mut filtered = Vec::new();
                if dual {
                    let (Some(cc), Some(z)) = (ray.correlation_coefficient(), ray.reflectivity())
                    else {
                        continue;
                    };
                    let valid = |m: &nexrad_model::data::MomentData, min: f32| {
                        let gates: Vec<_> = m
                            .iter()
                            .map(|v| matches!(v,MomentValue::Value(x) if x.is_finite() && x >= min))
                            .collect();
                        let start = m.first_gate_range_km();
                        let delta = m.gate_interval_km();
                        let count = m.gate_count();
                        move |range| {
                            gate_index(range, start, delta, count)
                                .and_then(|i| gates.get(i))
                                .copied()
                                .unwrap_or(false)
                        }
                    };
                    let good_cc = valid(cc, 0.8);
                    let echo = valid(z, 10.);
                    filtered = data
                        .iter()
                        .enumerate()
                        .map(|(i, v)| {
                            let range = first + i as f64 * spacing;
                            match v {
                                MomentValue::Value(x)
                                    if x.is_finite() && good_cc(range) && echo(range) =>
                                {
                                    Some(x)
                                }
                                _ => None,
                            }
                        })
                        .collect();
                    if moment == Moment::SpecificDifferentialPhase {
                        let mut kdp = crate::kdp::from_differential_phase(
                            &filtered,
                            1,
                            filtered.len(),
                            spacing as f32,
                        );
                        for (i, v) in kdp.iter_mut().enumerate() {
                            // A fitted slope may exist across a missing gate. Do
                            // not give that hole the provenance of a real sample.
                            let Some(rate) = *v else { continue };
                            // Reject discontinuities and noisy phase fits before
                            // maximum aggregation. Never clamp a spike into a peak.
                            let Some(center) = filtered[i] else {
                                *v = None;
                                continue;
                            };
                            let mut n = 0;
                            let mut sum = 0.;
                            let mut squares = 0.;
                            for (j, phase) in filtered[i - 4..=i + 4].iter().enumerate() {
                                let Some(phi) = phase else { continue };
                                let expected = 2. * rate * spacing as f32 * (j as f32 - 4.);
                                let residual =
                                    (phi - center - expected + 180.).rem_euclid(360.) - 180.;
                                n += 1;
                                sum += residual;
                                squares += residual * residual;
                            }
                            let count = n as f32;
                            if n < 7
                                || squares / count - (sum / count).powi(2) > 25.
                                || !(-10.0..=15.0).contains(&rate)
                            {
                                *v = None;
                            }
                        }
                        filtered = kdp;
                    }
                }
                for (gate, reflectivity) in data.iter().take(data.gate_count().into()).enumerate() {
                    let reflectivity = if dual {
                        let Some(value) = filtered[gate] else {
                            continue;
                        };
                        MomentValue::Value(value)
                    } else {
                        reflectivity
                    };
                    let MomentValue::Value(dbz) = reflectivity else {
                        continue;
                    };
                    if !dbz.is_finite() {
                        continue;
                    }
                    let slant_km = first + gate as f64 * spacing;
                    if slant_km <= 0. {
                        continue;
                    }
                    let height_km = xsection::beam_height_km(slant_km, el);
                    if !(0.0..=top_km).contains(&height_km) {
                        continue;
                    }
                    let ground = xsection::ground_from_slant_km(slant_km, el);
                    let (x, y) = (ground * east - center_km[0], ground * north - center_km[1]);
                    if x.abs() > half_km || y.abs() > half_km {
                        continue;
                    }
                    let k = (height_km / top_km * (nz - 1) as f64).round() as usize;
                    let slot = &mut winners[(k * n + horizontal(y)) * n + horizontal(x)];
                    if slot.is_none_or(|prev| stronger(moment, dbz, prev.dbz)) {
                        // Iteration is capped at the transmitted u16 gate count.
                        *slot = Some(Winner {
                            ray: id,
                            gate: gate as u16,
                            dbz,
                        });
                    }
                }
            }
        }
        Some(MeasuredGrid {
            n,
            nz,
            half_km,
            top_km,
            samples: Samples::Peak { winners, sources },
        })
    }

    pub fn measured_grid(
        &self,
        n: usize,
        nz: usize,
        half_km: f64,
        top_km: f64,
    ) -> Option<MeasuredGrid> {
        let mut points: Vec<Option<Beam>> = empty_cells(n, nz, half_km, top_km)?;
        let dz = top_km / (nz - 1) as f64;
        let axis = |i: usize| half_km * (2. * i as f64 / (n - 1) as f64 - 1.);
        for j in 0..n {
            for i in 0..n {
                for (_, beam) in self.column_xy(axis(i), axis(j)) {
                    let Some(b) = beam else { continue };
                    if !matches!(b.reflectivity,MomentValue::Value(dbz) if dbz.is_finite())
                        || !(0.0..=top_km).contains(&b.height_km)
                    {
                        continue;
                    }
                    let k = (b.height_km / dz).round() as usize;
                    let h = k as f64 * dz;
                    let slot = &mut points[(k * n + j) * n + i];
                    if slot.is_none_or(|prev| (b.height_km - h).abs() < (prev.height_km - h).abs())
                    {
                        *slot = Some(b);
                    }
                }
            }
        }
        Some(MeasuredGrid {
            n,
            nz,
            half_km,
            top_km,
            samples: Samples::Point(points),
        })
    }
}

fn empty_cells<T: Copy>(n: usize, nz: usize, half_km: f64, top_km: f64) -> Option<Vec<Option<T>>> {
    if !(2..=192).contains(&n)
        || !(2..=48).contains(&nz)
        || !half_km.is_finite()
        || half_km <= 0.
        || !top_km.is_finite()
        || top_km <= 0.
    {
        return None;
    }
    let dz = top_km / (nz - 1) as f64;
    if !dz.is_normal() {
        return None;
    }
    let mut samples = Vec::new();
    samples.try_reserve_exact(n * n * nz).ok()?;
    samples.resize(n * n * nz, None);
    Some(samples)
}

impl MeasuredGrid {
    pub fn aggregation(&self) -> Aggregation {
        match self.samples {
            Samples::Point(_) => Aggregation::Point,
            Samples::Peak { .. } => Aggregation::Peak,
        }
    }

    pub fn sample(&self, index: usize) -> Option<Beam> {
        match &self.samples {
            Samples::Point(points) => *points.get(index)?,
            Samples::Peak { winners, sources } => {
                let w = (*winners.get(index)?)?;
                Some(sources[usize::from(w.ray.get()) - 1].beam(w))
            }
        }
    }

    pub fn samples(&self) -> impl Iterator<Item = Option<Beam>> + '_ {
        let count = match &self.samples {
            Samples::Point(points) => points.len(),
            Samples::Peak { winners, .. } => winners.len(),
        };
        (0..count).map(|i| self.sample(i))
    }

    /// Quantize only at the upload boundary. The inspector uses unencoded samples.
    pub fn texture(&self) -> Vec<u8> {
        let (min, max) = Moment::Reflectivity.value_range();
        let encode = |v: f32| 2 + (((v - min) / (max - min)).clamp(0., 1.) * 253.).round() as u8;
        match &self.samples {
            Samples::Point(points) => points
                .iter()
                .map(|sample| match sample.map(|b| b.reflectivity) {
                    Some(MomentValue::Value(v)) => encode(v),
                    _ => 0,
                })
                .collect(),
            Samples::Peak { winners, .. } => winners
                .iter()
                .map(|w| w.map_or(0, |w| encode(w.dbz)))
                .collect(),
        }
    }
}

pub mod snapshot;

#[cfg(test)]
mod tests;
