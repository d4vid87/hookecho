//! Golden tests: the Rust decoder vs. JSON emitted by MetPy's `Level3File` (see gen_golden.py).

use nexrad_level3::decode;

#[test]
fn source_clocks_are_not_collapsed_into_message_transmission_time() {
    // Real fixture bytes, ICD 2620001AD Figure 3-6 PDB halfwords 21-26.
    for (bytes, day, scan, generated, transmitted) in [
        (include_bytes!("data/nst_tlx.l3").as_slice(), 18353, 174, 390, 393),
        (include_bytes!("data/tz0_okc.l3").as_slice(), 20667, 62833, 62902, 62903),
        (include_bytes!("data/dvl_tlx.l3").as_slice(), 20655, 1772, 1980, 1983),
        (include_bytes!("data/eet_tlx.l3").as_slice(), 20655, 1772, 1980, 1983),
    ] {
        let product = decode(bytes).unwrap();
        assert_eq!((product.volume_scan_date, product.volume_scan_time), (day, scan));
        assert_eq!((product.generation_date, product.generation_time), (day, generated));
        assert_eq!((product.modified_julian_date, product.seconds_since_midnight), (day, transmitted));
    }
}

#[derive(serde::Deserialize)]
struct GoldenCell {
    id: String,
    x: f32,
    y: f32,
}

#[derive(serde::Deserialize)]
struct Golden {
    prod_code: i16,
    lat: f32,
    lon: f32,
    cells: Vec<GoldenCell>,
}

#[test]
fn nst_matches_metpy_golden() {
    let bytes = include_bytes!("data/nst_tlx.l3");
    let golden: Golden = serde_json::from_str(include_str!("data/nst_tlx.golden.json")).unwrap();

    let p = decode(bytes).expect("decode NST");
    assert_eq!(p.code, golden.prod_code, "product code");
    assert!(
        p.modified_julian_date > 15_000,
        "real product date retained"
    );
    assert!(
        p.seconds_since_midnight < 86_400,
        "real product time retained"
    );
    assert!(
        (p.lat - golden.lat).abs() < 0.001,
        "lat {} vs {}",
        p.lat,
        golden.lat
    );
    assert!(
        (p.lon - golden.lon).abs() < 0.001,
        "lon {} vs {}",
        p.lon,
        golden.lon
    );

    // Same set of cells (id + position) as MetPy, order-independent.
    let mut mine: Vec<_> = p
        .cells
        .iter()
        .map(|c| (c.id.clone(), c.x_km, c.y_km))
        .collect();
    mine.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(mine.len(), golden.cells.len(), "cell count");
    for (got, want) in mine.iter().zip(&golden.cells) {
        assert_eq!(got.0, want.id, "cell id");
        assert!(
            (got.1 - want.x).abs() < 0.01,
            "cell {} x {} vs {}",
            want.id,
            got.1,
            want.x
        );
        assert!(
            (got.2 - want.y).abs() < 0.01,
            "cell {} y {} vs {}",
            want.id,
            got.2,
            want.y
        );
    }

    // The tabular block should carry the storm attribute table.
    let tab = p.tabular.expect("NST tabular");
    assert!(
        tab.contains("STORM"),
        "tabular has storm table: {:?}",
        &tab[..tab.len().min(80)]
    );

    // The graphic block should carry the per-cell DBZM/HGT lines.
    let graphic = p.graphic.expect("NST graphic");
    assert!(
        graphic.contains("DBZM"),
        "graphic has DBZM line: {:?}",
        &graphic[..graphic.len().min(80)]
    );

    // Packet 23 (SCIT past position) yields past-track polylines with >= 2 points each.
    assert!(!p.past_tracks.is_empty(), "NST has past tracks");
    assert!(
        p.past_tracks.iter().all(|t| t.len() >= 2),
        "each track has >= 2 points"
    );
}

#[derive(serde::Deserialize)]
struct GoldenSample {
    rad: usize,
    bin: usize,
    level: u8,
    value: Option<f32>,
}

#[derive(serde::Deserialize)]
struct RadialGolden {
    prod_code: i16,
    lat: f32,
    lon: f32,
    nrad: usize,
    nbins: usize,
    first: u16,
    thresholds: Vec<i32>,
    max_level: u8,
    samples: Vec<GoldenSample>,
}

#[test]
fn dvl_matches_metpy_golden() {
    let p = decode(include_bytes!("data/dvl_tlx.l3")).expect("decode DVL");
    let g: RadialGolden = serde_json::from_str(include_str!("data/dvl_tlx.golden.json")).unwrap();
    assert_eq!(p.code, g.prod_code, "product code");
    assert!(
        (p.lat - g.lat).abs() < 0.001 && (p.lon - g.lon).abs() < 0.001,
        "radar location"
    );
    let r = p.radial.as_ref().expect("DVL radial array");
    assert_eq!(r.radials.len(), g.nrad, "radial count");
    assert_eq!(r.nbins as usize, g.nbins, "bin count");
    assert_eq!(r.first_bin, g.first, "first bin");
    // Thresholds decode (u16 bit patterns preserved through i16 storage).
    for (i, t) in g.thresholds.iter().enumerate() {
        assert_eq!(p.thresholds[i] as u16, *t as u16, "threshold {i}");
    }
    let maxlvl = r
        .radials
        .iter()
        .flat_map(|rad| rad.levels.iter().copied())
        .max()
        .unwrap_or(0);
    assert_eq!(maxlvl, g.max_level, "max data level");
    for s in &g.samples {
        let level = r.radials[s.rad].levels[s.bin];
        assert_eq!(level, s.level, "sampled level rad={} bin={}", s.rad, s.bin);
        match (nexrad_level3::dvl_value(level, &p.thresholds), s.value) {
            (Some(v), Some(want)) => assert!((v - want).abs() < 0.5, "DVL value {v} vs {want}"),
            (None, None) => {}
            (a, b) => panic!("DVL missing-ness mismatch: {a:?} vs {b:?}"),
        }
    }
}

#[test]
fn eet_matches_metpy_golden() {
    let p = decode(include_bytes!("data/eet_tlx.l3")).expect("decode EET");
    let g: RadialGolden = serde_json::from_str(include_str!("data/eet_tlx.golden.json")).unwrap();
    assert_eq!(p.code, g.prod_code, "product code");
    let r = p.radial.as_ref().expect("EET radial array");
    assert_eq!(r.radials.len(), g.nrad, "radial count");
    assert_eq!(r.nbins as usize, g.nbins, "bin count");
    for (i, t) in g.thresholds.iter().enumerate() {
        assert_eq!(p.thresholds[i] as u16, *t as u16, "threshold {i}");
    }
    for s in &g.samples {
        let level = r.radials[s.rad].levels[s.bin];
        assert_eq!(level, s.level, "sampled level rad={} bin={}", s.rad, s.bin);
        match (nexrad_level3::eet_value(level, &p.thresholds), s.value) {
            (Some((kft, _topped)), Some(want)) => {
                assert!((kft - want).abs() < 0.5, "EET value {kft} vs {want}")
            }
            (None, None) => {}
            (a, b) => panic!("EET missing-ness mismatch: {a:?} vs {b:?}"),
        }
    }
}

#[test]
fn icd_float16_known_vectors() {
    use nexrad_level3::icd_float16;
    // exp=0 → frac/512; 0x0000 = 0.
    assert_eq!(icd_float16(0x0000), 0.0);
    // exp=16 (bias) → 2^0 * (1 + frac/1024). 0x4000 = exp 16, frac 0 → 1.0.
    assert!((icd_float16(0x4000) - 1.0).abs() < 1e-6);
    // Sign bit set negates.
    assert!((icd_float16(0xC000) + 1.0).abs() < 1e-6);
}

#[test]
fn nmd_mesocyclone_decodes() {
    let p = decode(include_bytes!("data/nmd_tlx.l3")).expect("decode NMD");
    assert_eq!(p.code, 141, "mesocyclone product code");
    assert!((p.lat - 35.333).abs() < 0.001, "radar lat");
    // NMD carries mesocyclone/MDA point features (packet 20).
    assert!(!p.meso.is_empty(), "at least one meso feature");
}

#[test]
fn dvl_rejects_a_negative_log_breakpoint() {
    // A garbled negative breakpoint used to wrap through `as u16` to ~65k, silently
    // decoding the entire product on the linear branch. It must refuse instead.
    let mut thr = [0i16; 16];
    thr[0] = 0x4000; // lin scale 1.0
    thr[2] = -5;
    thr[3] = 0x4000; // log scale 1.0
    assert_eq!(nexrad_level3::dvl_value(100, &thr), None);
}

#[test]
fn live_daa_and_dsa_decode_with_header_scales_and_no_data() {
    let daa = decode(include_bytes!("data/daa_tlx.l3")).expect("decode public DAA 170");
    let dsa = decode(include_bytes!("data/dsa_tlx.l3")).expect("decode public DSA 172");
    assert_eq!((daa.code, dsa.code), (170, 172));
    for product in [&daa, &dsa] {
        let radial = product.radial.as_ref().expect("digital precipitation is radial");
        assert_eq!((radial.nbins, radial.radials.len()), (920, 360));
        assert_eq!(nexrad_level3::accumulation_mm(0, &product.thresholds), None);
    }
    // NOAA ICD 2620001: the header floats encode hundredths of an inch. These observed TLX
    // headers give DAA scale=1.2524655/offset=0.8747535 and DSA scale=0.2/offset=0.
    let daa_mm = nexrad_level3::accumulation_mm(25, &daa.thresholds).unwrap();
    let dsa_mm = nexrad_level3::accumulation_mm(50, &dsa.thresholds).unwrap();
    assert!((daa_mm - 4.8926).abs() < 0.001);
    assert!((dsa_mm - 63.5).abs() < 0.001);
}

#[test]
fn live_oha_decodes_af1f_rle_and_categorical_thresholds() {
    let product = decode(include_bytes!("data/oha_tlx.l3")).expect("decode public OHA 169");
    assert_eq!(product.code, 169);
    let radial = product.radial.as_ref().expect("AF1F radial packet");
    assert_eq!((radial.first_bin, radial.nbins, radial.radials.len()), (0, 115, 360));
    assert!(radial.radials.iter().all(|r| r.levels.len() == 115));
    assert_eq!(nexrad_level3::accumulation_band_mm(0, &product.thresholds), None);
    assert!((nexrad_level3::accumulation_band_mm(2, &product.thresholds).unwrap() - 2.54).abs() < 0.001);
    assert!((nexrad_level3::accumulation_band_mm(3, &product.thresholds).unwrap() - 6.35).abs() < 0.001);
}

/// TDWR terminal-radar base reflectivity (product 180). The packet-16 reader is product-agnostic,
/// so the interesting part is that the TDWR flavour of the PDB decodes the same way — including
/// the elevation angle, which is the only place a TDWR tilt announces itself.
#[test]
fn tdwr_base_reflectivity_matches_metpy_golden() {
    let p = decode(include_bytes!("data/tz0_okc.l3")).expect("decode TZ0");
    let g: RadialGolden = serde_json::from_str(include_str!("data/tz0_okc.golden.json")).unwrap();
    assert_eq!(p.code, g.prod_code, "product code");
    assert!(
        (p.lat - g.lat).abs() < 0.001 && (p.lon - g.lon).abs() < 0.001,
        "radar location"
    );
    assert_eq!(p.elevation_deg, Some(0.5), "TDWR lowest tilt");
    let r = p.radial.as_ref().expect("TZ0 radial array");
    assert_eq!(r.radials.len(), g.nrad, "radial count");
    assert_eq!(r.nbins as usize, g.nbins, "bin count");
    assert_eq!(r.first_bin, g.first, "first bin");
    let maxlvl = r
        .radials
        .iter()
        .flat_map(|rad| rad.levels.iter().copied())
        .max()
        .unwrap_or(0);
    assert_eq!(maxlvl, g.max_level, "max data level");
    // TDWR digital products carry plain tenths thresholds, same as N0B.
    for s in &g.samples {
        let level = r.radials[s.rad].levels[s.bin];
        assert_eq!(level, s.level, "sampled level rad={} bin={}", s.rad, s.bin);
        match (nexrad_level3::n0b_value(level, &p.thresholds), s.value) {
            (Some(v), Some(want)) => assert!((v - want).abs() < 0.01, "TZ0 value {v} vs {want}"),
            (None, None) => {}
            (a, b) => panic!("TZ0 missing-ness mismatch: {a:?} vs {b:?}"),
        }
    }
}

#[test]
fn n0g_matches_metpy_golden() {
    let p = decode(include_bytes!("data/n0g_tlx.l3")).expect("decode N0G");
    let g: RadialGolden = serde_json::from_str(include_str!("data/n0g_tlx.golden.json")).unwrap();
    assert_eq!(p.code, g.prod_code, "product code");
    assert!(
        (p.lat - g.lat).abs() < 0.001 && (p.lon - g.lon).abs() < 0.001,
        "radar location"
    );
    let r = p.radial.as_ref().expect("N0G radial array");
    assert_eq!(r.radials.len(), g.nrad, "radial count");
    assert_eq!(r.nbins as usize, g.nbins, "bin count");
    assert_eq!(r.first_bin, g.first, "first bin");
    for (i, t) in g.thresholds.iter().enumerate() {
        assert_eq!(p.thresholds[i] as u16, *t as u16, "threshold {i}");
    }
    for s in &g.samples {
        let level = r.radials[s.rad].levels[s.bin];
        assert_eq!(level, s.level, "sampled level rad={} bin={}", s.rad, s.bin);
        match (nexrad_level3::n0g_value(level, &p.thresholds), s.value) {
            (Some(v), Some(want)) => assert!((v - want).abs() < 0.01, "N0G value {v} vs {want}"),
            (None, None) => {}
            (a, b) => panic!("N0G missing-ness mismatch: {a:?} vs {b:?}"),
        }
    }
    // Below-threshold and range-folded levels carry no velocity.
    assert_eq!(nexrad_level3::n0g_value(0, &p.thresholds), None);
    assert_eq!(nexrad_level3::n0g_value(1, &p.thresholds), None);
    assert_eq!(nexrad_level3::n0g_value(2, &p.thresholds), Some(-63.5));
}

#[test]
fn complete_sweep_handles_packet16_rounding_without_filling_missing_beams() {
    use nexrad_level3::{azimuth_rows, Radial, RadialArray};

    // THOU TZ0, 2026-12-13 03:28 UTC. The final beam ends at 100.7° and
    // the first begins at 100.8°. The product encodes tenths of a degree.
    let mut array = RadialArray {
        first_bin: 0,
        nbins: 1,
        radials: (0..360)
            .map(|i| Radial {
                start_deg: (100.7 + i as f32) % 360.0,
                delta_deg: 1.0,
                levels: vec![106],
            })
            .collect(),
    };
    array.radials[0].start_deg = 100.8;
    array.radials[1].start_deg = 101.8;
    array.radials[1].delta_deg = 0.9;
    let coverage = |array: &RadialArray| {
        let mut hits = [0; 720];
        for (beam, width) in array.display_radials() {
            for row in azimuth_rows(beam.start_deg, width) {
                hits[row] += 1;
            }
        }
        hits
    };
    assert_eq!(coverage(&array), [1; 720]);
    array.radials.pop();
    let partial = coverage(&array);
    assert_eq!(&partial[199..202], &[0, 0, 0]);
    assert_eq!(partial.iter().sum::<usize>(), 717);
    assert_eq!(azimuth_rows(90.0, 0.0).count(), 0);
    assert_eq!(azimuth_rows(90.0, -0.5).count(), 0);
}
