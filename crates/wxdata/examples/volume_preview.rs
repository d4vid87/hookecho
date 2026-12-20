//! Export sparse, full-precision REF maxima from local Level II files.
//! Each record is little endian. See scripts/web/volume-preview/data.mjs.
use anyhow::{ensure, Context, Result};
use nexrad_model::data::MomentValue;
use serde_json::json;
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
};
use wxdata::{level2, volume3d::native::NativeVolume};

fn export(src: &Path, dest: &Path, center: [f64; 2]) -> Result<()> {
    let scan = level2::decode_volume(fs::read(src)?)?;
    let site = scan.site().context("missing radar site")?;
    let chronology = level2::cut_chronology(&scan);
    let start = chronology
        .iter()
        .map(|c| c.started_at_ms)
        .min()
        .context("missing rays")?;
    let end = chronology.iter().map(|c| c.ended_at_ms).max().unwrap();
    let v = NativeVolume::new(&scan, start, end).context("unsupported scan plan")?;
    let cuts = v.acquisition().collect::<Vec<_>>();
    let first = cuts.iter().map(|c| c.1).min().unwrap();
    let last = cuts.iter().map(|c| c.2).max().unwrap();
    let grid = v
        .peak_window(center, 161, 37, 40., 18.)
        .context("grid unavailable")?;
    let mut f = BufWriter::new(fs::File::create(dest.with_extension("bin"))?);
    let mut count = 0;
    let mut strongest = f32::NEG_INFINITY;
    for (index, sample) in grid.samples().enumerate() {
        let Some(b) = sample else { continue };
        let MomentValue::Value(dbz) = b.reflectivity else {
            anyhow::bail!("unsupported gate")
        };
        // 32 bytes. Preserve native dBZ and ray coordinates before any color conversion.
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
        strongest = strongest.max(dbz);
    }
    f.flush()?;
    ensure!(count > 0, "empty coverage");
    let meta = json!({"version":1,"station":site.identifier_string(),"center":center,"lon":site.longitude(),"lat":site.latitude(),"vcp":scan.coverage_pattern_number(),"first":first,"last":last,"cuts":cuts,"count":count,"n":grid.n,"nz":grid.nz,"half":grid.half_km,"top":grid.top_km,"peak":strongest});
    fs::write(dest.with_extension("json"), serde_json::to_vec(&meta)?)?;
    println!("{}: {count} cells, {strongest} dBZ", dest.display());
    Ok(())
}

fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    ensure!(
        args.len() == 4,
        "usage: volume_preview ARCHIVE OUT_PREFIX EAST_KM NORTH_KM"
    );
    export(
        Path::new(&args[0]),
        Path::new(&args[1]),
        [args[2].parse()?, args[3].parse()?],
    )
}
