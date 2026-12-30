use super::*;
use crate::render::{FieldLayer, MrmsUpload};

/// Station REF uses half-dBZ codes. Compare in the actual display encoding
/// (R8 truncates, R16 rounds), keeping palette sampling independent.
pub(super) fn ref_code(min: f32, precise: bool) -> u16 {
    let (lo, hi) = Moment::Reflectivity.value_range();
    let native = (min.clamp(lo,hi) * 2.).ceil() * 0.5;
    if precise { level2::encode_display16(native, lo, hi) }
    else { 2 + ((native-lo)/(hi-lo)*253.) as u16 }
}

pub(super) fn encoded_floor(s: &BinnedSweep, threshold: Option<f32>) -> Option<f32> {
    if s.moment != Moment::Reflectivity || (s.value_min,s.value_max) != Moment::Reflectivity.value_range() {
        return threshold;
    }
    let precise = s.data16.is_some();
    let code = ref_code(threshold?, precise);
    Some(s.value_min + (code-2) as f32 / if precise {65533.} else {253.} * (s.value_max-s.value_min))
}

/// The reference app's NORMAL radius is 230 km for the observed KFWS reflectivity and velocity sweeps;
/// their FULL radii differ with gate depth. Keep the source texture intact and clip only the
/// shader's displayed gate count, so switching modes needs no data fetch or texture rebuild.
pub(super) fn apply_coverage_range(upload: &mut RadarUpload, full_coverage: bool, nexrad: bool) {
    if full_coverage || !nexrad {
        return;
    }
    let first = upload.uniform[2];
    let spacing = upload.uniform[3];
    if !spacing.is_finite() || spacing <= 0.0 {
        return;
    }
    let standard_gates = standard_gate_count(first, spacing);
    upload.uniform[5] = standard_gates.min(upload.gate_count as f32);
}

fn standard_gate_count(first: f32, spacing: f32) -> f32 {
    ((230. - first) / spacing).ceil().max(1.)
}

pub(super) fn outside_display_range(sweep: &BinnedSweep, gate: usize) -> bool {
    gate as f32 >= standard_gate_count(sweep.first_gate_km, sweep.gate_interval_km)
}

/// Convert a binned sweep into a GPU upload with its world-space bounding box.
///
/// `threshold` (physical units) is baked into the color LUT; `None` shows all values.
/// `smooth` enables bilinear sampling in the shader. `table` selects the colormap.
/// `storm_uv` is the storm motion (east, north) in m/s for storm-relative velocity, or
/// `None` for ground-relative. `precip` is the MRMS surface precipitation-type field, when the
/// user has asked for reflectivity to be tinted by it.
pub(super) fn to_shared_upload(
    sweep: Arc<BinnedSweep>, table: &ColorTable, threshold: Option<f32>, smooth: bool,
    storm_uv: Option<(f32, f32)>, precip: Option<&PrecipGrid>, lut_only: bool,
) -> RadarUpload {
    // Build the inexpensive palette/uniform first; retain the immutable gates only when needed.
    let mut upload = to_upload(&sweep, table, threshold, smooth, storm_uv, precip, true);
    if !lut_only {
        if let Some(grid) = precip.filter(|_| sweep.moment == Moment::Reflectivity) {
            upload.precip_flag = grid.classes.clone();
        }
        upload.shared_sweep = Some(sweep);
    }
    upload.lut_only = lut_only;
    upload
}

pub(crate) fn to_upload(
    s: &BinnedSweep,
    table: &ColorTable,
    threshold: Option<f32>,
    smooth: bool,
    storm_uv: Option<(f32, f32)>,
    precip: Option<&PrecipGrid>,
    // Only the color table changed, so the sweep and precipitation-flag bytes the GPU already
    // holds are still correct and are not copied.
    lut_only: bool,
) -> RadarUpload {
    use crate::render::mercator::lonlat_to_world;
    let max_range_km = s.first_gate_km + s.gate_count as f32 * s.gate_interval_km;
    let dlat = (max_range_km / 111.32) as f64;
    let coslat = (s.radar_lat as f64 * std::f64::consts::PI / 180.0)
        .cos()
        .max(0.01);
    let dlon = (max_range_km as f64 / 111.32) / coslat;
    let (lat, lon) = (s.radar_lat as f64, s.radar_lon as f64);
    let (wx0, wy0) = lonlat_to_world(lon - dlon, lat + dlat);
    let (wx1, wy1) = lonlat_to_world(lon + dlon, lat - dlat);
    // Premultiply storm motion into raw-index units (raw = 2 + t*253, t over value_span).
    let code_max = if s.data16.is_some() { 65535.0 } else { 255.0 };
    let per_ms = (code_max - 2.0) / (s.value_max - s.value_min).max(f32::EPSILON);
    let (srv, me, mn) = match storm_uv {
        Some((e, n)) => (1.0, e * per_ms, n * per_ms),
        None => (0.0, 0.0, 0.0),
    };
    // Only reflectivity is tinted: the tint says what kind of precipitation an echo is, and
    // that is not a statement about a velocity or a correlation coefficient.
    let tint = precip.filter(|_| s.moment == Moment::Reflectivity);
    let mut threshold = encoded_floor(s, threshold);
    // A precise gate blends two palette entries. Leave both visible for the
    // first accepted return and reject lower codes before blending in WGSL.
    let precise_ref = s.moment == Moment::Reflectivity && s.data16.is_some();
    let min_code = if precise_ref { threshold.map_or(0., |min|
        2. + ((min-s.value_min)*per_ms).round()) } else { 0. };
    if precise_ref { threshold = None; }
    let base = crate::colormap::bake_lut_width(table, (s.value_min, s.value_max), threshold, if s.data16.is_some() { 1024 } else { 256 });
    // Three rows, always. When the tint is off they are identical, which costs 2 KB and keeps
    // the shader and the bind group the same shape in both cases.
    let mut lut = Vec::with_capacity(base.len() * 3);
    lut.extend_from_slice(&base);
    for kind in [
        crate::colormap::PrecipTint::Snow,
        crate::colormap::PrecipTint::Mix,
    ] {
        match tint {
            Some(_) => lut.extend_from_slice(&crate::colormap::tint_lut_width(&base, kind)),
            None => lut.extend_from_slice(&base),
        }
    }
    let (precip_flag, flag_nx, flag_ny, flag_w, flag_n, flag_e, flag_s) = match tint {
        Some(g) => (
            if lut_only {
                Vec::new()
            } else {
                g.classes.clone()
            },
            g.nx,
            g.ny,
            g.west,
            g.north,
            g.east,
            g.south,
        ),
        None => (Vec::new(), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
    };

    RadarUpload {
        upload_token: 0,
        shared_sweep: None,
        cache_loop: false,
        sector_opacity: None,
        az_bins: s.az_bins as u32,
        gate_count: s.gate_count as u32,
        data: if lut_only { Vec::new() } else { s.data.clone() },
        data16: s.data16.as_ref().map(|d| if lut_only { Vec::new() } else { d.clone() }),
        uniform: [
            s.radar_lat,
            s.radar_lon,
            s.first_gate_km,
            s.gate_interval_km,
            s.az_bins as f32,
            s.gate_count as f32,
            if smooth { 1.0 } else { 0.0 },
            srv,
            if precise_ref { min_code } else { me },
            mn,
            if tint.is_some() { 1.0 } else { 0.0 },
            flag_nx,
            flag_ny,
            flag_w,
            flag_n,
            flag_e,
            flag_s,
            0.55,
            code_max,
            0.0,
        ],
        lut,
        precip_flag,
        world_min: [wx0 as f32, wy0 as f32],
        world_max: [wx1 as f32, wy1 as f32],
        lut_only,
    }
}

/// MRMS surface precipitation classes on their own lat/lon grid, ready for the GPU.
pub(crate) struct PrecipGrid {
    /// One byte per cell: 0 rain, 1 snow, 2 mix.
    pub classes: Vec<u8>,
    pub nx: f32,
    pub ny: f32,
    pub west: f32,
    pub north: f32,
    pub east: f32,
    pub south: f32,
}

impl PrecipGrid {
    pub(super) fn new(f: &wxdata::mrms::MrmsField) -> Self {
        Self {
            classes: f.values.iter().map(|v| precip_class(*v)).collect(),
            nx: f.nx as f32,
            ny: f.ny as f32,
            west: f.lon_west as f32,
            north: f.lat_north as f32,
            east: f.lon_east as f32,
            south: f.lat_south as f32,
        }
    }
}

/// MRMS `PrecipFlag` categories collapsed to the three the tint distinguishes.
///
/// The product carries more classes than that — several flavours of rain, hail, tropical rain —
/// but colouring reflectivity is a coarse statement and only three destinations exist. Hail and
/// convective rain stay on the rain ramp deliberately: they are the cases where the existing
/// reflectivity colours already carry the meaning.
fn precip_class(flag: f32) -> u8 {
    match flag as i32 {
        // 3 snow, 4 wet snow.
        3 | 4 => 1,
        // 6 freezing rain, 7 ice pellets/sleet.
        6 | 7 => 2,
        _ => 0,
    }
}

/// Reflectivity at a lon/lat off a binned sweep, by inverting the polar bin geometry. `None`
/// outside the sweep's gates; below-threshold bins read as -inf (in coverage, but no echo).
pub(super) fn refl_sampler(sweep: &wxdata::level2::BinnedSweep) -> impl Fn(f64, f64) -> Option<f32> + '_ {
    let span = (sweep.value_max - sweep.value_min).max(1e-3);
    let radar = [sweep.radar_lon as f64, sweep.radar_lat as f64];
    move |lon: f64, lat: f64| {
        let (range_km, bearing) = crate::geo::great_circle(radar, [lon, lat]);
        let gate = ((range_km as f32 - sweep.first_gate_km) / sweep.gate_interval_km).round();
        if gate < 0.0 || gate as usize >= sweep.gate_count {
            return None;
        }
        let az = (bearing / 360.0 * sweep.az_bins as f64).round() as usize % sweep.az_bins;
        let v = sweep.data[az * sweep.gate_count + gate as usize];
        if v < 2 {
            return Some(f32::NEG_INFINITY);
        }
        Some(sweep.value_min + (v as f32 - 2.0) / 253.0 * span)
    }
}

/// Convert an MRMS reflectivity field into a GPU upload: dBZ → 2..=255 index band
/// (no-data/NaN → 0 = transparent), the reflectivity color LUT, and the grid's
/// mercator world-space quad (plate-carrée corners projected).
pub(super) fn mrms_upload(f: &wxdata::mrms::MrmsField, table: &ColorTable) -> crate::render::MrmsUpload {
    use crate::render::mercator::lonlat_to_world;
    let (vmin, vmax) = Moment::Reflectivity.value_range();
    let span = (vmax - vmin).max(f32::EPSILON);
    let data: Vec<u8> = f
        .values
        .iter()
        .map(|&v| {
            if v.is_nan() {
                0
            } else {
                let t = ((v - vmin) / span).clamp(0.0, 1.0);
                (2.0 + t * 253.0) as u8
            }
        })
        .collect();
    let (wx0, wy0) = lonlat_to_world(f.lon_west, f.lat_north);
    let (wx1, wy1) = lonlat_to_world(f.lon_east, f.lat_south);
    crate::render::MrmsUpload {
        data: data.into(),
        rgba: false,
        nx: f.nx as u32,
        ny: f.ny as u32,
        world_min: [wx0 as f32, wy0 as f32],
        world_max: [wx1 as f32, wy1 as f32],
        uniform: [
            f.lon_west as f32,
            f.lat_north as f32,
            f.lon_east as f32,
            f.lat_south as f32,
            f.nx as f32,
            f.ny as f32,
            1.0, // opacity; rewritten per frame from settings.field_opacity
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
        ],
        lut: crate::colormap::bake_lut(table, (vmin, vmax), None).to_vec(),
    }
}

pub(super) fn rgb_upload(image: &wxdata::abi::RgbImage) -> crate::render::MrmsUpload {
    use crate::render::mercator::lonlat_to_world;
    let (wx0, wy0) = lonlat_to_world(image.lon_west, image.lat_north);
    let (wx1, wy1) = lonlat_to_world(image.lon_east, image.lat_south);
    crate::render::MrmsUpload {
        data: Arc::new(image.pixels.iter().flatten().copied().collect()),
        rgba: true,
        nx: image.width as u32,
        ny: image.height as u32,
        world_min: [wx0 as f32, wy0 as f32],
        world_max: [wx1 as f32, wy1 as f32],
        uniform: [
            image.lon_west as f32,
            image.lat_north as f32,
            image.lon_east as f32,
            image.lat_south as f32,
            image.width as f32,
            image.height as f32,
            1.0,
            1.0,
            0.0,
            0.0,
            0.0,
            0.0,
        ],
        lut: vec![0; 256 * 4],
    }
}

/// Build a field-layer GPU upload from a grid: `map` turns each cell value into a LUT index
/// (0 = transparent, 2..=255 = data), `lut` is the 256-entry RGBA color table.
pub(crate) fn field_index_upload(
    f: &wxdata::mrms::MrmsField,
    map: impl Fn(f32) -> u8,
    lut: Vec<u8>,
) -> crate::render::MrmsUpload {
    use crate::render::mercator::lonlat_to_world;
    let data: Vec<u8> = f
        .values
        .iter()
        .map(|&v| if v.is_nan() { 0 } else { map(v) })
        .collect();
    let (wx0, wy0) = lonlat_to_world(f.lon_west, f.lat_north);
    let (wx1, wy1) = lonlat_to_world(f.lon_east, f.lat_south);
    crate::render::MrmsUpload {
        data: data.into(),
        rgba: false,
        nx: f.nx as u32,
        ny: f.ny as u32,
        world_min: [wx0 as f32, wy0 as f32],
        world_max: [wx1 as f32, wy1 as f32],
        uniform: [
            f.lon_west as f32,
            f.lat_north as f32,
            f.lon_east as f32,
            f.lat_south as f32,
            f.nx as f32,
            f.ny as f32,
            1.0, // opacity; rewritten per frame from settings.field_opacity
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
        ],
        lut,
    }
}

/// Interpolate a 256-entry RGBA LUT from `(t, [r,g,b])` stops; index 0 is always transparent.
pub(super) fn ramp_lut(stops: &[(f32, [u8; 3])]) -> Vec<u8> {
    ramp_lut_a(stops, 255)
}

/// Like [`ramp_lut`] but with a caller-chosen opacity for non-zero indices (index 0 stays clear).
/// Environment overlays (CAPE/SRH) use a translucent alpha so the basemap reads through.
pub(super) fn ramp_lut_a(stops: &[(f32, [u8; 3])], alpha: u8) -> Vec<u8> {
    let mut lut = vec![0u8; 256 * 4];
    for i in 0..256 {
        let t = i as f32 / 255.0;
        let mut rgb = stops[0].1;
        for w in stops.windows(2) {
            let (t0, c0) = w[0];
            let (t1, c1) = w[1];
            if t >= t0 && t <= t1 {
                let k = ((t - t0) / (t1 - t0)).clamp(0.0, 1.0);
                rgb = [
                    (c0[0] as f32 + (c1[0] as f32 - c0[0] as f32) * k) as u8,
                    (c0[1] as f32 + (c1[1] as f32 - c0[1] as f32) * k) as u8,
                    (c0[2] as f32 + (c1[2] as f32 - c0[2] as f32) * k) as u8,
                ];
                break;
            }
        }
        let a = if i == 0 { 0 } else { alpha };
        lut[i * 4..i * 4 + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], a]);
    }
    lut
}

/// Build a 256-entry categorical LUT: every listed `(index, rgb)` gets `alpha`, all others clear.
/// Used for the MRMS precipitation-type flag (discrete categories, not a continuous ramp).
pub(super) fn categorical_lut(slots: &[(u8, [u8; 3])], alpha: u8) -> Vec<u8> {
    let mut lut = vec![0u8; 256 * 4];
    for &(i, rgb) in slots {
        let o = i as usize * 4;
        lut[o..o + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], alpha]);
    }
    lut
}

/// Lightning-density upload (strikes/km²/min → log index), kept public for the headless harness.
pub(crate) fn lightning_upload(f: &wxdata::mrms::MrmsField) -> crate::render::MrmsUpload {
    let map = |v: f32| {
        if v <= 0.0 {
            0
        } else {
            (2.0 + ((v.log10() + 1.7) / 2.0).clamp(0.0, 1.0) * 253.0) as u8
        }
    };
    field_index_upload(
        f,
        map,
        ramp_lut(&[
            (0.0, [255, 255, 255]),
            (0.35, [255, 240, 120]),
            (0.65, [255, 160, 40]),
            (1.0, [230, 60, 200]),
        ]),
    )
}

/// Build the GPU upload for an index-mapped field layer (everything except the reflectivity
/// mosaic, which needs the app's color table). Kept public for the headless harness.
pub(crate) fn field_upload_indexed(
    layer: crate::render::FieldLayer,
    f: &wxdata::mrms::MrmsField,
) -> crate::render::MrmsUpload {
    field_upload_indexed_filtered(layer, f, 0)
}

/// Apply an optional MESH size filter to the display texture only. The retained field keeps
/// every native value for interrogation and a new threshold can reuse it without a network fetch.
pub(crate) fn field_upload_indexed_filtered(
    layer: crate::render::FieldLayer,
    f: &wxdata::mrms::MrmsField,
    hail_threshold_inches: u8,
) -> crate::render::MrmsUpload {
    use crate::render::field_ramps::{ramp_for, FieldScale};
    use crate::render::FieldLayer as FL;
    // Lightning keeps its own mapping (density counts, not a physical scale).
    if layer == FL::Lightning {
        return lightning_upload(f);
    }
    let Some(r) = ramp_for(layer) else {
        // The reflectivity-palette layers (mosaic, HRRR) route through the app method instead.
        return field_index_upload(f, |_| 0, vec![0u8; 256 * 4]);
    };
    let lut = match r.scale {
        FieldScale::Ramp { stops, .. } => crate::render::field_ramps::bake_ramp_lut(stops, r.alpha),
        FieldScale::Categorical(cats) => {
            let slots: Vec<(u8, [u8; 3])> = cats.iter().map(|&(i, rgb, _)| (i, rgb)).collect();
            categorical_lut(&slots, r.alpha)
        }
    };
    let threshold_mm = (layer == FL::HailSwath && hail_threshold_inches > 0)
        .then_some(hail_threshold_inches.min(3) as f32 * 25.4);
    field_index_upload(f, |v| if threshold_mm.is_some_and(|minimum| v < minimum) { 0 } else { r.index(v) }, lut)
}

// Local column maxima are computed from a scan, so unlike the registered
// MRMS products they have no descriptor. They share the same dBZ encoding.
fn uses_reflectivity_palette(layer: FieldLayer) -> bool {
    layer == FieldLayer::CompositeLocal
        || layer.descriptor().is_some_and(|d| d.palette_key == "reflectivity")
}

/// Retain the displayed indices by Arc. The renderer recognizes the same allocation
/// and only writes the small LUT when the palette changes.
pub(super) struct ReflectivityUpload {
    upload: MrmsUpload,
    palette_gen: u64,
    cutoff: Option<f32>,
    pending: bool,
}

impl ReflectivityUpload {
    pub(super) fn new(upload: MrmsUpload, palette_gen: u64) -> Self {
        Self { upload, palette_gen, cutoff: None, pending: true }
    }

    /// Another view is borrowing this texture. Restore it on our next draw.
    pub(super) fn requeue(&mut self) {
        self.pending = true;
    }

    pub(super) fn take_update(&mut self, palettes: &Palettes, cutoff: Option<f32>) -> Option<MrmsUpload> {
        // Both choices can change between requesting a frame and its first draw.
        if self.palette_gen != palettes.gen || self.cutoff != cutoff {
            self.upload.lut = crate::colormap::bake_lut(
                palettes.table(Moment::Reflectivity), Moment::Reflectivity.value_range(), cutoff,
            ).to_vec();
            self.palette_gen = palettes.gen;
            self.cutoff = cutoff;
            self.pending = true;
        }
        std::mem::take(&mut self.pending).then(|| self.upload.clone())
    }
}

impl FieldState {
    pub(super) fn take_field_upload(
        &mut self, layer: FieldLayer, settings: &crate::settings::Settings,
    ) -> Option<MrmsUpload> {
        use crate::colormap;
        if colormap::layer_code(layer).is_none() {
            return self.pending.take();
        }
        let palette = colormap::layer_palette(layer, settings);
        let key = palette.map(|(p, _)| p.name);
        if let Some(fresh) = self.pending.take() {
            self.palette_grid = Some((key, fresh));
        } else if self.palette_grid.as_ref()?.0 == key {
            return None;
        }
        let (last, original) = self.palette_grid.as_mut()?;
        *last = key;
        let mut upload = original.clone();
        if let Some((p, range)) = palette {
            upload.lut = colormap::bake_lut_width(&p.table, range, None, 256);
            // Indexed grids reserve both 0 and 1 for no data.
            upload.lut[..8].fill(0);
        }
        Some(upload)
    }

    pub(super) fn queue_field_upload(&mut self, layer: FieldLayer, upload: MrmsUpload, palette_gen: u64) {
        if uses_reflectivity_palette(layer) {
            self.reflectivity_upload = Some(ReflectivityUpload::new(upload, palette_gen));
        } else {
            self.pending = Some(upload);
        }
    }
}

impl HookEchoApp {
    /// Build the GPU upload for `layer` from its freshly-fetched grid, picking the value→index
    /// mapping and color LUT that suit the product's units.
    pub(super) fn field_upload(
        &self,
        layer: crate::render::FieldLayer,
        f: &wxdata::mrms::MrmsField,
    ) -> crate::render::MrmsUpload {
        if uses_reflectivity_palette(layer) {
            mrms_upload(f, self.palettes.table(Moment::Reflectivity))
        } else {
            field_upload_indexed_filtered(layer, f, self.hail_threshold_inches)
        }
    }
}

#[cfg(test)]
#[test]
fn station_gate_filter_includes_the_cutoff_in_both_encodings() {
    for precise in [false,true] {
        let encode = |v: f32| if precise { level2::encode_display16(v,-32.,95.) }
            else { 2 + ((v+32.)/127.*253.) as u16 };
        let cutoff = ref_code(16.,precise);
        assert!(encode(15.5) < cutoff);
        assert_eq!(encode(16.),cutoff);
        assert!(encode(16.5) > cutoff);
        assert_eq!(ref_code(16.1,precise), encode(16.5));
    }
}
