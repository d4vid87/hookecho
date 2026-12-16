//! Benchmarks for the per-volume hot paths: the derived-product integrals and the sweep binning
//! every product goes through.
//!
//! Synthetic sweeps, because no Level 2 volume is committed to this repo (they are tens of MB).
//! That makes these a regression tripwire on the *algorithms* — a change that doubles the cost of
//! `derive` shows up here — rather than a claim about any real storm. Point
//! `HOOKECHO_BENCH_VOLUME` at a downloaded volume to bench decode + bin on real data.
//!
//!   cargo bench -p wxdata

use criterion::{criterion_group, criterion_main, Criterion};
use wxdata::derived::DerivedOpts;
use wxdata::level2::{BinnedSweep, Moment};
use wxdata::product_dsl::{EnvironmentValues, Product, ProductDefinition};

/// A full ladder of uniform reflectivity tilts — same shape the derived tests use, at a volume's
/// worth of azimuths and gates.
fn sweeps(dbz: f32) -> Vec<BinnedSweep> {
    const ELEVS: [f32; 9] = [0.5, 1.5, 2.4, 3.4, 4.3, 6.0, 9.9, 14.6, 19.5];
    ELEVS
        .iter()
        .map(|&e| BinnedSweep {
            data16: None,
            moment: Moment::Reflectivity,
            az_bins: 720,
            gate_count: 400,
            data: vec![((dbz + 32.0) / 127.0 * 253.0 + 2.0) as u8; 720 * 400],
            first_gate_km: 2.0,
            gate_interval_km: 0.25,
            radar_lat: 35.0,
            radar_lon: -97.0,
            elevation_deg: e,
            value_min: -32.0,
            value_max: 95.0,
        })
        .collect()
}

fn bench_derived(c: &mut Criterion) {
    let s = sweeps(45.0);
    let opts = DerivedOpts {
        etop_dbz: 18.0,
        time: chrono::Utc::now(),
        ..Default::default()
    };
    let mut g = c.benchmark_group("derived");
    g.sample_size(10);
    g.bench_function("derive", |b| {
        b.iter(|| wxdata::derived::derive(std::hint::black_box(&s), &opts))
    });
    g.bench_function("hail", |b| {
        b.iter(|| wxdata::derived::hail(std::hint::black_box(&s), 4.0, 7.5, &opts))
    });
    g.finish();
}

fn bench_volume3d(c: &mut Criterion) {
    let mut sweeps = sweeps(45.0);
    for sweep in &mut sweeps {
        // Cover the full 150 km box, including the far corners at high elevation.
        sweep.gate_count = 920;
        sweep
            .data
            .resize(sweep.az_bins * sweep.gate_count, sweep.data[0]);
    }
    let mut g = c.benchmark_group("volume3d");
    g.sample_size(10);
    g.bench_function("build", |b| {
        b.iter(|| wxdata::volume3d::build(std::hint::black_box(&sweeps), 192, 48, 150.0, 18.0))
    });
    g.bench_function("cappi", |b| {
        b.iter(|| wxdata::volume3d::cappi(std::hint::black_box(&sweeps), 4.0, 256, 150.0))
    });
    g.finish();
}

fn bench_dualpol(c: &mut Criterion) {
    let z = sweeps(45.0);
    let mut cc = sweeps(45.0);
    for s in &mut cc {
        s.moment = Moment::CorrelationCoefficient;
        s.value_min = 0.0;
        s.value_max = 1.05;
    }
    let mut g = c.benchmark_group("dualpol");
    g.sample_size(10);
    g.bench_function("tbss", |b| {
        b.iter(|| wxdata::dualpol::tbss(&z[0], &cc[0], 60.0, 20.0, 0.8, 4.0, 150.0))
    });
    g.bench_function("zdr_columns", |b| {
        b.iter(|| wxdata::dualpol::zdr_columns(&z, &z, 3.0, 1.0, 1.0, 40.0, 100.0))
    });
    g.bench_function("bright_band", |b| {
        b.iter(|| wxdata::dualpol::bright_band(&cc, &z, 6.0))
    });
    g.finish();
}

fn bench_product_dsl(c: &mut Criterion) {
    let reflectivity = sweeps(45.0).remove(0);
    let mut correlation = reflectivity.clone();
    correlation.moment = Moment::CorrelationCoefficient;
    correlation.value_min = 0.0;
    correlation.value_max = 1.05;
    correlation.data.fill(230);
    let product = Product::compile(ProductDefinition {
        version: 1,
        name: "dual-pol score".into(),
        description: String::new(),
        units: "score".into(),
        inputs: vec![Moment::Reflectivity, Moment::CorrelationCoefficient],
        expression: "if(REF >= 40, clamp(REF * CC, 0, 100), 0)".into(),
        palette: "REF".into(),
        min: 0.0,
        max: 100.0,
        missing: -999.0,
        environment: Vec::new(),
    })
    .unwrap();
    let mut g = c.benchmark_group("product_dsl");
    g.sample_size(10);
    g.bench_function("full_sweep", |b| {
        b.iter(|| {
            product.sweep(
                std::hint::black_box(&[
                    (Moment::Reflectivity, &reflectivity),
                    (Moment::CorrelationCoefficient, &correlation),
                ]),
                EnvironmentValues::default(),
            )
        })
    });
    g.finish();
}

/// Decode + bin a real volume, when one is pointed at: `HOOKECHO_BENCH_VOLUME=/path/to/volume`.
/// Silently skipped otherwise — this repo commits no Level 2 fixture.
fn bench_real_volume(c: &mut Criterion) {
    let Ok(path) = std::env::var("HOOKECHO_BENCH_VOLUME") else {
        return;
    };
    let Ok(bytes) = std::fs::read(&path) else {
        eprintln!("HOOKECHO_BENCH_VOLUME={path} is not readable; skipping");
        return;
    };
    let mut g = c.benchmark_group("volume");
    g.sample_size(10);
    g.bench_function("decode", |b| {
        b.iter(|| wxdata::level2::decode_volume(std::hint::black_box(bytes.clone())))
    });
    if let Ok(scan) = wxdata::level2::decode_volume(bytes) {
        g.bench_function("bin_sweep", |b| {
            b.iter(|| wxdata::level2::bin_scan(&scan, Moment::Reflectivity, 0))
        });
    }
    g.finish();
}

criterion_group!(
    benches,
    bench_derived,
    bench_volume3d,
    bench_dualpol,
    bench_product_dsl,
    bench_real_volume
);
criterion_main!(benches);
