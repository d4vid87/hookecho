//! Same sparse grid and binary layout for the archive verifier and the live viewer.
use super::{NativeVolume, Scan};
use crate::{
    level2::{self, Moment},
    xsection,
};
use anyhow::{ensure, Context, Result};
use nexrad_model::data::{MomentValue, RadialStatus};
use serde_json::{json, Value};
use std::io::Write;

/// Accept one delimited Level II volume only. Sector gaps remain unsupported.
/// Never combine the previous scan's retained rays with a partial acquisition.
pub fn completed(
    scan: &Scan,
    station: &str,
    start: i64,
    lon: f64,
    lat: f64,
) -> Result<(Value, Vec<u8>)> {
    completed_product(scan, station, start, lon, lat, Moment::Reflectivity)
}

pub fn completed_product(
    scan: &Scan,
    station: &str,
    start: i64,
    lon: f64,
    lat: f64,
    moment: Moment,
) -> Result<(Value, Vec<u8>)> {
    checked(scan, station, start, lon, lat, moment, false)
}

/// Only a named historical file may use registry coordinates in place of
/// missing message 1 metadata. Never relabel a modern scan or fill missing cuts.
pub fn from_archive(
    mut scan: Scan,
    station: &str,
    start: i64,
    lon: f64,
    lat: f64,
    moment: Moment,
) -> Result<(Value, Vec<u8>)> {
    let legacy = scan.site().is_none()
        && start < 1230768000000
        && scan.coverage_pattern().elevation_cuts().is_empty();
    if legacy {
        scan = level2::with_registry_site(scan, station);
    }
    checked(&scan, station, start, lon, lat, moment, legacy)
}

fn checked(
    scan: &Scan,
    station: &str,
    start: i64,
    lon: f64,
    lat: f64,
    moment: Moment,
    legacy: bool,
) -> Result<(Value, Vec<u8>)> {
    ensure!(
        (-180.0..=180.).contains(&lon) && (-90.0..=90.).contains(&lat),
        "Invalid map center"
    );
    let site = scan.site().context("Missing site metadata")?;
    ensure!(site.identifier_string() == station, "Radar site mismatch");
    let rays = || scan.sweeps().iter().flat_map(|s| s.radials());
    let mut starts = rays().filter(|r| r.radial_status() == RadialStatus::ScanStart);
    let mut ends = rays().filter(|r| r.radial_status() == RadialStatus::ScanEnd);
    let first = starts
        .next()
        .context("Missing volume start")?
        .collection_timestamp();
    let last = ends
        .next()
        .context("Missing volume end")?
        .collection_timestamp();
    ensure!(
        starts.next().is_none()
            && ends.next().is_none()
            && last > first
            && last - first <= 20 * 60 * 1000
            && first.abs_diff(start) < 2000
            && rays().all(|r| (first..=last).contains(&r.collection_timestamp())),
        "Inconsistent volume times"
    );
    let (km, bearing) =
        xsection::dist_bearing(site.longitude().into(), site.latitude().into(), lon, lat);
    let (east, north) = bearing.to_radians().sin_cos();
    let (mut meta, records) = encode_product(scan, [km * east, km * north], moment, legacy)?;
    ensure!(
        meta["cuts"].as_array().is_some_and(|cuts| cuts.len() >= 2),
        "Need two or more elevations for this product"
    );
    meta["legacy"] = json!(legacy);
    meta["map"] = json!([lon, lat]);
    meta["completeMs"] = json!(last);
    Ok((meta, records))
}

/// Keep the original measured gate even when several gates occupy one cell.
pub fn encode(scan: &Scan, center: [f64; 2]) -> Result<(Value, Vec<u8>)> {
    encode_product(scan, center, Moment::Reflectivity, false)
}

fn encode_product(
    scan: &Scan,
    center: [f64; 2],
    moment: Moment,
    legacy: bool,
) -> Result<(Value, Vec<u8>)> {
    let product = match moment {
        Moment::Reflectivity => "ref",
        Moment::Velocity => "vel",
        Moment::SpectrumWidth => "sw",
        Moment::CorrelationCoefficient => "cc",
        Moment::DifferentialReflectivity => "zdr",
        Moment::SpecificDifferentialPhase => "kdp",
        _ => anyhow::bail!("Unsupported product"),
    };
    let site = scan.site().context("missing radar site")?;
    let chronology = level2::cut_chronology(scan);
    let start = chronology
        .iter()
        .map(|c| c.started_at_ms)
        .min()
        .context("missing rays")?;
    let end = chronology.iter().map(|c| c.ended_at_ms).max().unwrap();
    let v = NativeVolume::for_product(scan, start, end, moment, legacy)
        .context("No measured elevations for this product")?;
    let cuts = v.acquisition().collect::<Vec<_>>();
    let first = cuts.iter().map(|c| c.1).min().unwrap();
    let last = cuts.iter().map(|c| c.2).max().unwrap();
    let grid = v
        .product_window(center, 161, 37, 40., 18., moment)
        .context("grid unavailable")?;
    let mut f = Vec::new();
    let mut count = 0;
    let mut strongest = f32::NEG_INFINITY;
    for (index, sample) in grid.samples().enumerate() {
        let Some(b) = sample else { continue };
        let MomentValue::Value(dbz) = b.reflectivity else {
            anyhow::bail!("unsupported gate")
        };
        // 32 bytes. Preserve native value and ray coordinates before any color conversion.
        f.write_all(&u32::try_from(index)?.to_le_bytes())?;
        for n in [
            dbz,
            b.azimuth_deg,
            b.elevation_deg,
            b.slant_km as f32,
            b.height_km as f32,
        ] {
            f.write_all(&n.to_le_bytes())?;
        }
        f.write_all(&u32::try_from(b.collected_ms - first)?.to_le_bytes())?;
        f.write_all(&u16::try_from(b.gate)?.to_le_bytes())?;
        f.write_all(&[b.cut, 0])?;
        count += 1;
        if count == 1 || super::stronger(moment, dbz, strongest) {
            strongest = dbz;
        }
    }

    ensure!(
        count > 0,
        "No measured echoes in this window. Center the map closer to radar returns."
    );
    let meta = json!({
        "version": 1, "product": product, "station": site.identifier_string(), "center": center,
        "lon": site.longitude(), "lat": site.latitude(), "vcp": scan.coverage_pattern_number().number(),
        "first": first, "last": last, "cuts": cuts, "count": count, "n": grid.n,
        "nz": grid.nz, "half": grid.half_km, "top": grid.top_km, "peak": strongest,
    });
    Ok((meta, f))
}
