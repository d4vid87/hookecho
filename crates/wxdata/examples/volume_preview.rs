//! Export measured REF maxima from local Level II files. See volume-preview/data.mjs.
use anyhow::{ensure, Result};
use std::{fs, path::Path};
use wxdata::{level2, volume3d::native::snapshot};

fn export(src: &Path, dest: &Path, center: [f64; 2]) -> Result<()> {
    let scan = level2::decode_volume(fs::read(src)?)?;
    let (meta, bytes) = snapshot::encode(&scan, center)?;
    fs::write(dest.with_extension("bin"), bytes)?;
    fs::write(dest.with_extension("json"), serde_json::to_vec(&meta)?)?;
    println!(
        "{}: {} cells, {} dBZ",
        dest.display(),
        meta["count"],
        meta["peak"]
    );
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
