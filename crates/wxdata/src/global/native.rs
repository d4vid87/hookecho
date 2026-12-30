//! Decode forecast overlays on their native regular grid. A max composite,
//! useful for reflectivity, would systematically warm a temperature map.

use super::{GlobalField, GlobalModel, MrmsField};
use anyhow::{ensure, Context};
use chrono::{DateTime, Utc};
use gribberish::{
    message::read_message,
    message_metadata::MessageMetadata,
    templates::product::tables::{
        DerivedForecastType, FixedSurfaceType, TypeOfStatisticalProcessing,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum Product {
    Standard(GlobalField),
    Precipitation { start: u16 },
    Reflectivity,
    // GEFS provides an interval total, IFS provides instantaneous tprate.
    EstimatedReflectivity { start: Option<u16> },
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(super) struct Request {
    pub product: Product,
    pub model: GlobalModel,
    pub run: DateTime<Utc>,
    pub fh: u16,
}

impl Request {
    /// Keep only the compressed inputs, the running sum and one decoded member.
    /// The control is first, followed by perturbations 1..50 in member order.
    fn decode(&self, messages: &[&[u8]]) -> anyhow::Result<MrmsField> {
        let count = if self.model == GlobalModel::EpsMean {
            51
        } else {
            1
        };
        ensure!(messages.len() == count, "incomplete global forecast");
        let valid = self.run + chrono::Duration::hours(i64::from(self.fh));
        let half_degree = self.fh > 240
            && matches!(
                self.model,
                GlobalModel::GefsMean | GlobalModel::GefsSpread | GlobalModel::GefsMember(_)
            );
        let nx = if self.model == GlobalModel::EcmwfHighRes {
            3600
        } else if half_degree {
            720
        } else {
            1440
        };
        let ny = nx / 2 + 1;
        let from_dateline = matches!(
            self.model,
            GlobalModel::Ecmwf | GlobalModel::EcmwfHighRes | GlobalModel::EpsMean
        );
        let mut sum = Vec::new();
        for (member, &raw) in messages.iter().enumerate() {
            let values = crate::task::guarded(|| -> anyhow::Result<_> {
                let msg = read_message(raw, 0).context("no forecast GRIB2 message")?;
                ensure!(
                    raw.get(7) == Some(&2) && msg.len() == raw.len() && raw.ends_with(b"7777"),
                    "invalid forecast GRIB2 message"
                );
                let meta = MessageMetadata::try_from(&msg).map_err(|e| anyhow::anyhow!("{e:?}"))?;
                let key = (
                    meta.discipline_value,
                    meta.category_value,
                    meta.parameter_value,
                );
                let surface = &meta.first_fixed_surface_type;
                let instant = meta.forecast_date == valid
                    && meta.forecast_end_date.is_none()
                    && meta.statistical_process.is_none();
                // REFC and ECMWF tp are centre-specific local parameters. Verify
                // section 1 (originating centre) before interpreting those codes.
                let centre = if from_dateline { 98 } else { 7 };
                ensure!(
                    raw.get(20..23) == Some(&[1, 0, centre]) && meta.reference_date == self.run,
                    "wrong GRIB centre or run"
                );
                let matches = match self.product {
                    Product::Standard(GlobalField::Temp2m) => {
                        instant
                            && key == (0, 0, 0)
                            && surface == &FixedSurfaceType::SpecifiedHeightLevelAboveGround
                            && meta.first_fixed_surface_value == Some(2.0)
                    }
                    Product::Reflectivity => {
                        instant
                            && self.model == GlobalModel::Gfs
                            && key == (0, 16, 196)
                            && surface == &FixedSurfaceType::EntireAtmosphere
                    }
                    Product::EstimatedReflectivity { start: None } => {
                        instant && from_dateline && key == (0, 1, 52)
                            && surface == &FixedSurfaceType::GroundOrWater
                    }
                    Product::Precipitation { start }
                    | Product::EstimatedReflectivity { start: Some(start) } => {
                        key == (0, 1, if from_dateline { 193 } else { 8 })
                            && surface == &FixedSurfaceType::GroundOrWater
                            && start < self.fh
                            && meta.statistical_process
                                == Some(TypeOfStatisticalProcessing::Accumulation)
                            && meta.forecast_date
                                == self.run + chrono::Duration::hours(i64::from(start))
                            && meta.forecast_end_date == Some(valid)
                    }
                    _ => false,
                };
                ensure!(
                    matches,
                    "unexpected GRIB variable, level or forecast interval"
                );
                let expected_member = match self.model {
                    GlobalModel::EpsMean if member > 0 => Some(member as u8),
                    GlobalModel::GefsMember(member) => Some(member),
                    _ => None,
                };
                let statistic = match self.model {
                    GlobalModel::GefsMean => Some(DerivedForecastType::UnweightedMean),
                    GlobalModel::GefsSpread => Some(DerivedForecastType::StandardDeviation),
                    _ => None,
                };
                ensure!(
                    meta.perturbation_number == expected_member
                        && meta.derived_forecast_type == statistic,
                    "wrong forecast member or statistic"
                );
                ensure!(
                    meta.is_regular_grid && meta.grid_shape == (ny, nx),
                    "unexpected forecast grid"
                );
                let (lat, lon) = meta.latlng();
                let step = 360.0 / nx as f64;
                let origin = if from_dateline { 180.0 } else { 0.0 };
                ensure!(
                    lat.len() == ny
                        && lon.len() == nx
                        && lat[0] == 90.0
                        && (lat[ny - 1] + 90.0).abs() < 1e-6
                        && lon[0] == origin
                        && (lon[1] - origin - step).abs() < 1e-6,
                    "unexpected forecast grid orientation"
                );
                let values = msg
                    .data()
                    .map_err(|e| anyhow::anyhow!("forecast decode: {e:?}"))?;
                ensure!(values.len() == nx * ny, "incomplete forecast grid");
                Ok(values)
            })
            .map_err(|_| anyhow::anyhow!("forecast GRIB decode panicked"))??;
            if member == 0 {
                sum = values;
            } else {
                // Invalid points remain missing rather than masquerading as a 51-member mean.
                for (total, value) in sum.iter_mut().zip(values) {
                    *total += value;
                }
            }
        }
        let mut field = if self.model == GlobalModel::EcmwfHighRes {
            north_america_grid(&sum, valid)
        } else {
            native_grid(&sum, nx, from_dateline, count, valid)
        };
        // NCEP kg/m² is numerically mm of water. ECMWF tp is metres of water.
        if from_dateline && matches!(self.product, Product::Precipitation { .. }) {
            for value in &mut field.values {
                *value *= 1000.;
            }
        }
        if let Product::EstimatedReflectivity { start } = self.product {
            // Convert the complete ensemble mean in the decoder worker, before
            // rendering, so the texture, map probes and playback all agree.
            let to_mm_hour = match (self.model, start) {
                (GlobalModel::GefsMean, Some(h)) => 1. / f32::from(self.fh - h),
                (GlobalModel::EcmwfHighRes | GlobalModel::EpsMean, None) => 3600.,
                _ => anyhow::bail!("unsupported reflectivity estimate"),
            };
            for value in &mut field.values {
                *value = rain_equivalent_dbz(*value * to_mm_hour);
            }
        }
        Ok(field)
    }
}

// Marshall–Palmer Z = 200 R^1.6, R in mm/h. A surface rain equivalent
// cannot resolve vertical maxima, hail or differences in hydrometeor phase.
fn rain_equivalent_dbz(rate: f32) -> f32 {
    if !rate.is_finite() || rate < 0. {
        f32::NAN
    } else if rate == 0. {
        -30. // clear-air floor, distinct from missing data
    } else {
        (10. * 200_f32.log10() + 16. * rate.log10()).max(-30.)
    }
}

/// Keep native 0.1° samples over North America on devices with 2048px textures.
/// Row 0 is 90° N, column 0 is 180° W. Bounds extend half a cell past the centres.
fn north_america_grid(data: &[f64], time: DateTime<Utc>) -> MrmsField {
    let mut values = Vec::with_capacity(1301 * 701);
    let (rows, _) = data.as_chunks::<3600>();
    for row in &rows[100..=800] {
        values.extend(row[100..=1400].iter().map(|&n| n as f32));
    }
    MrmsField {
        values,
        nx: 1301,
        ny: 701,
        lon_west: -170.05,
        lon_east: -39.95,
        lat_north: 80.05,
        lat_south: 9.95,
        time,
    }
}

fn native_grid(
    data: &[f64],
    nx: usize,
    from_dateline: bool,
    count: usize,
    time: DateTime<Utc>,
) -> MrmsField {
    // NOAA starts at Greenwich; ECMWF starts at the dateline. Repeat the first
    // sample at +180 so bilinear reads stay defined on both sides of the seam.
    let ny = data.len() / nx;
    let split = if from_dateline { 0 } else { nx / 2 };
    let mut values = Vec::with_capacity((nx + 1) * ny);
    for row in data.chunks_exact(nx) {
        let (east, west) = row.split_at(split);
        values.extend(
            west.iter()
                .chain(east)
                .chain(&west[..1])
                .map(|&n| (n / count as f64) as f32),
        );
    }
    let edge = 180.0 / nx as f64;
    MrmsField {
        values,
        nx: nx + 1,
        ny,
        lon_west: -180.0 - edge,
        lon_east: 180.0 + edge,
        lat_north: 90.0 + edge,
        lat_south: -90.0 - edge,
        time,
    }
}

pub(super) async fn decode(request: Request, messages: Vec<Vec<u8>>) -> anyhow::Result<MrmsField> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
        crate::task::blocking_limited(&SLOTS, move || {
            request.decode(&messages.iter().map(Vec::as_slice).collect::<Vec<_>>())
        })
        .await?
    }
    #[cfg(target_arch = "wasm32")]
    {
        let slices: Vec<_> = messages.iter().map(Vec::as_slice).collect();
        let payload = worker_payload(request, &slices)?;
        match crate::wasm_worker::decode_model(payload).await {
            Ok(response) => Ok(postcard::from_bytes(&response)?),
            Err(crate::wasm_worker::Error::Unavailable) => request.decode(&slices),
            Err(e) => anyhow::bail!("{e}"),
        }
    }
}

// Serialize each GRIB as one byte block. Encoding the EPS payload as
// individual u8s would perform ~17 million serializer calls on the UI thread.
#[cfg(any(target_arch = "wasm32", test))]
fn worker_payload(request: Request, slices: &[&[u8]]) -> anyhow::Result<Vec<u8>> {
    #[derive(serde::Serialize)]
    struct Grib<'a>(#[serde(serialize_with = "crate::worker_array::serialize")] &'a [u8]);
    let mut packet = Vec::with_capacity(slices.iter().map(|s| s.len()).sum::<usize>() + 512);
    packet.extend_from_slice(b"HE-GLOBAL\0");
    let inputs = slices.iter().map(|s| Grib(s)).collect::<Vec<_>>();
    Ok(postcard::to_extend(&(request, inputs), packet)?)
}

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn decode_worker(payload: &[u8]) -> anyhow::Result<Vec<u8>> {
    let (request, messages): (Request, Vec<&[u8]>) = postcard::from_bytes(payload)?;
    Ok(postcard::to_allocvec(&request.decode(&messages)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflectivity_estimate_distinguishes_dry_cells_from_missing_data() {
        for missing in [f32::NAN, -1., f32::INFINITY] {
            assert!(rain_equivalent_dbz(missing).is_nan());
        }
        assert!(rain_equivalent_dbz(0.) < 5.);
        assert!((rain_equivalent_dbz(1.) - 23.0103).abs() < 0.001);
        assert!((rain_equivalent_dbz(10.) - 39.0103).abs() < 0.001);
    }

    #[test]
    fn native_centres_and_dateline_survive_longitude_wrap() {
        let time = Utc::now();
        let noaa = native_grid(
            &[3., 4., 1., 2., 7., 8., 5., 6., 11., 12., 9., 10.],
            4,
            false,
            1,
            time,
        );
        let ecmwf = native_grid(
            &[1., 2., 3., 4., 5., 6., 7., 8., 9., 10., 11., 12.],
            4,
            true,
            1,
            time,
        );
        assert_eq!(noaa.values, ecmwf.values);
        assert_eq!(ecmwf.sample_bilinear(-180., 0.), Some(5.));
        assert_eq!(ecmwf.sample_bilinear(180., 0.), Some(5.));
        assert_eq!(ecmwf.sample_bilinear(-90., 0.), Some(6.));
        assert_eq!(ecmwf.sample_bilinear(-45., 0.), Some(6.5));
        assert_eq!(ecmwf.sample_bilinear(0., 90.), Some(3.));
    }

    #[test]
    fn north_america_crop_preserves_native_cell_centres() {
        let mut data = vec![0.; 3600 * 1801];
        data[520 * 3600 + 820] = 285.;
        data[521 * 3600 + 821] = 284.;
        let field = north_america_grid(&data, Utc::now());
        assert_eq!((field.nx, field.ny), (1301, 701));
        assert_eq!(field.sample_bilinear(-98., 38.), Some(285.));
        assert_eq!(field.sample_bilinear(-97.9, 37.9), Some(284.));
        assert_eq!(field.sample_bilinear(0., 51.), None);
    }

    #[test]
    fn control_only_is_never_an_ensemble_mean() {
        let request = Request {
            product: Product::Standard(GlobalField::Temp2m),
            model: GlobalModel::EpsMean,
            run: Utc::now(),
            fh: 6,
        };
        let input = vec![b"control".as_slice()];
        let payload = worker_payload(request, &input).unwrap();
        let error = crate::hrrr::decode_worker(payload).unwrap_err();
        assert!(error.to_string().contains("incomplete global forecast"));
    }

    /// A zero-bit constant field has no packed body, so full-size native EPS
    /// grids fit in tiny fixtures. Member n reports 250+n kelvin.
    fn ifs_message(member: u8, accumulation: bool) -> Vec<u8> {
        let mut message = vec![0; 16];
        message[..4].copy_from_slice(b"GRIB");
        message[7] = 2;
        let mut section = |n: u8, body: &[u8]| {
            message.extend_from_slice(&((body.len() + 5) as u32).to_be_bytes());
            message.push(n);
            message.extend_from_slice(body);
        };
        section(1, &[0, 98, 0, 0, 32, 0, 1, 7, 234, 12, 21, 12, 0, 0, 0, 1]); // 2026-12-21 12Z
        let mut grid = [0; 67];
        let cells = (1440u32 * 721).to_be_bytes();
        grid[1..5].copy_from_slice(&cells);
        grid[9] = 6;
        grid[25..29].copy_from_slice(&1440u32.to_be_bytes());
        grid[29..33].copy_from_slice(&721u32.to_be_bytes());
        grid[41..45].copy_from_slice(&90_000_000u32.to_be_bytes());
        grid[45..49].copy_from_slice(&180_000_000u32.to_be_bytes());
        grid[50..54].copy_from_slice(&(90_000_000u32 | (1 << 31)).to_be_bytes());
        grid[54..58].copy_from_slice(&179_750_000u32.to_be_bytes());
        grid[58..62].copy_from_slice(&250_000u32.to_be_bytes());
        grid[62..66].copy_from_slice(&250_000u32.to_be_bytes());
        section(3, &grid);
        let mut product = vec![0; 29];
        product[12] = 1; // hours
        product[16] = 6;
        product[17] = 103; // above ground
        product[22] = 2; // metres
        product[23] = 255;
        if member > 0 {
            product[3] = 1;
            product.extend([255, member, 51]);
        }
        let constant = if accumulation {
            // GRIB 4.8. Total precipitation, 12–18 UTC, 0.0125 metres.
            product[3..6].copy_from_slice(&[8, 1, 193]);
            product[16..23].copy_from_slice(&[0, 1, 0, 0, 0, 0, 0]);
            product.extend([7, 234, 12, 21, 18, 0, 0, 1, 0, 0, 0, 0]);
            product.extend([1, 2, 1, 0, 0, 0, 6, 255, 0, 0, 0, 0]);
            0.0125
        } else {
            250.0 + f32::from(member)
        };
        section(4, &product);
        let mut packing = [0; 16];
        packing[..4].copy_from_slice(&cells);
        packing[6..10].copy_from_slice(&constant.to_be_bytes());
        section(5, &packing);
        section(6, &[255]);
        section(7, &[]);
        message.extend_from_slice(b"7777");
        let len = (message.len() as u64).to_be_bytes();
        message[8..16].copy_from_slice(&len);
        message
    }

    #[test]
    fn ifs_accumulation_converts_metres_once_and_checks_both_endpoints() {
        let request = Request {
            product: Product::Precipitation { start: 0 },
            model: GlobalModel::Ecmwf,
            run: "2026-12-21T12:00:00Z".parse().unwrap(),
            fh: 6,
        };
        let raw = ifs_message(0, true);
        let field = request.decode(&[&raw]).unwrap();
        assert_eq!(field.sample_bilinear(-98., 38.), Some(12.5));
        assert_eq!(field.time, request.run + chrono::Duration::hours(6));
        let wrong_start = Request {
            product: Product::Precipitation { start: 3 },
            ..request
        };
        assert!(wrong_start.decode(&[&raw]).is_err());
        assert!(Request { fh: 9, ..request }.decode(&[&raw]).is_err());
        assert!(request.decode(&[&ifs_message(0, false)]).is_err());
    }

    #[test]
    fn worker_means_all_members_and_rejects_substitution_or_cross_cycle_mix() {
        let request = Request {
            product: Product::Standard(GlobalField::Temp2m),
            model: GlobalModel::EpsMean,
            run: "2026-12-21T12:00:00Z".parse().unwrap(),
            fh: 6,
        };
        let messages = (0..=50).map(|n| ifs_message(n, false)).collect::<Vec<_>>();
        let mut slices = messages.iter().map(Vec::as_slice).collect::<Vec<_>>();
        let payload = worker_payload(request, &slices).unwrap();
        let out = crate::hrrr::decode_worker(payload).unwrap();
        let field: MrmsField = postcard::from_bytes(&out).unwrap();
        assert_eq!(field.time, request.run + chrono::Duration::hours(6));
        assert_eq!(field.sample_bilinear(-98., 38.), Some(275.0));
        assert!(Request { fh: 9, ..request }.decode(&slices).is_err());
        slices[1] = slices[2];
        assert!(request.decode(&slices).is_err());
    }

    #[tokio::test]
    #[ignore = "network: includes a complete ECMWF IFS ensemble (~18 MB)"]
    async fn global_temperature_live() {
        let http = reqwest::Client::new();
        for (model, lead) in [
            (GlobalModel::Gfs, 6),
            (GlobalModel::GefsMean, 6),
            (GlobalModel::GefsMean, 384),
            (GlobalModel::GefsSpread, 6),
            (GlobalModel::GefsMember(0), 6),
            (GlobalModel::GefsMember(3), 6),
            (GlobalModel::Ecmwf, 6),
            (GlobalModel::EcmwfHighRes, 6),
            (GlobalModel::EpsMean, 6),
        ] {
            let start = std::time::Instant::now();
            let f = super::super::fetch(&http, model, super::super::GlobalField::Temp2m, lead)
                .await
                .unwrap_or_else(|e| panic!("{model:?} F{lead}: {e}"));
            let sample = f.field.sample_bilinear(-98., 38.).unwrap();
            eprintln!(
                "{model:?} {} F{lead} at 38°N 98°W: {sample} K in {:?}",
                f.run,
                start.elapsed()
            );
            assert_eq!(f.field.time, f.valid());
            if model == GlobalModel::EcmwfHighRes {
                assert_eq!((f.field.nx, f.field.ny), (1301, 701));
                assert_eq!(f.field.sample_bilinear(0., 51.), None);
            } else {
                assert_eq!(f.field.ny, if lead > 240 { 361 } else { 721 });
            }
            if model == GlobalModel::GefsSpread {
                assert!((0.0..50.).contains(&sample));
            } else {
                assert!((200.0..330.).contains(&sample));
            }
        }
    }

    #[tokio::test]
    #[ignore = "network: includes one 51-member IFS precipitation mean"]
    async fn global_precipitation_live() {
        let http = reqwest::Client::new();
        for (model, lead, start) in [
            (GlobalModel::Gfs, 9, 0),
            (GlobalModel::Gfs, 384, 0),
            (GlobalModel::GefsMean, 9, 6),
            (GlobalModel::GefsMean, 384, 378),
            (GlobalModel::EcmwfHighRes, 6, 0),
            (GlobalModel::EcmwfHighRes, 360, 0),
            (GlobalModel::EpsMean, 6, 0),
        ] {
            let (f, from) = super::super::fetch_precipitation(&http, model, lead)
                .await
                .unwrap_or_else(|e| panic!("{model:?} F{lead}: {e}"));
            assert_eq!(from, start);
            assert_eq!(f.field.time, f.valid());
            let peak = f.field.values.iter().copied().fold(0., f32::max);
            let sample = f.field.sample_bilinear(-95.2, 25.3).unwrap();
            eprintln!(
                "{model:?} {} F{from}–F{lead}: {peak} mm peak, {sample} mm at 25.3°N 95.2°W",
                f.run
            );
            assert!(peak > 1.0 && peak < 5000.0);
            assert!(sample >= 0. && sample <= peak);
        }
    }

    #[tokio::test]
    #[ignore = "network: GFS native REFC"]
    async fn global_reflectivity_live() {
        let http = reqwest::Client::new();
        for lead in [0, 6, 384] {
            let f = super::super::fetch_reflectivity(&http, GlobalModel::Gfs, lead)
                .await
                .unwrap();
            let peak = f.field.values.iter().copied().fold(0., f32::max);
            eprintln!("GFS REFC {} F{lead}: {peak} dBZ peak", f.run);
            assert_eq!(f.field.time, f.valid());
            assert!(peak > 10.0 && peak < 100.0);
        }
    }
}
