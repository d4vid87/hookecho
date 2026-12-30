use super::{
    uploads::{categorical_lut, ramp_lut, ramp_lut_a}, distinct_tilts, glm_style, rgb_upload, windy_url,
};

#[test]
fn reflectivity_palette_recolors_resident_and_late_frames_without_repacking() {
    use super::{mrms_upload, uploads::ReflectivityUpload, FieldState, Moment, Palettes};
    use crate::render::FieldLayer as FL;
    use std::sync::Arc;

    let grid = wxdata::mrms::MrmsField {
        values: vec![30.0, f32::NAN], nx: 2, ny: 1,
        lon_west: -98.0, lon_east: -96.0, lat_north: 35.0, lat_south: 34.0,
        time: chrono::Utc::now(),
    };
    let mut palettes = Palettes::default();
    let moment = Moment::Reflectivity;
    let original = mrms_upload(&grid, palettes.table(moment));
    // An observed mosaic can still be in flight while the forecast is already displayed.
    let mut late = ReflectivityUpload::new(original.clone(), palettes.gen);
    let mut paths: [Option<std::path::PathBuf>; Moment::ALL.len()] = Default::default();
    paths[moment.index()] = Some("builtin:SparkRadar".into());
    palettes.reload(&paths);
    let expected = mrms_upload(&grid, palettes.table(moment));
    assert_ne!(original.lut, expected.lut);
    assert_eq!(late.take_update(&palettes, None).unwrap().lut, expected.lut);
    assert!(late.take_update(&palettes, None).is_none());

    let initial = Palettes::default();
    for layer in [FL::Mrms, FL::MrmsLowLevel, FL::MrmsReflectivityTrail, FL::Mosaic, FL::Hrrr, FL::CompositeLocal] {
        let mut state = FieldState::default();
        state.queue_field_upload(layer, original.clone(), initial.gen);
        let shown = state.reflectivity_upload.as_mut().unwrap();
        assert_eq!(shown.take_update(&initial, None).unwrap().lut, original.lut);
        assert!(shown.take_update(&initial, None).is_none());
        let updated = shown.take_update(&palettes, None).unwrap();
        assert!(Arc::ptr_eq(&updated.data, &original.data));
        assert_eq!(updated.lut, expected.lut, "{layer:?}");
        assert!(shown.take_update(&palettes, None).is_none());
        let alpha = usize::from(original.data[0]) * 4 + 3;
        assert_ne!(updated.lut[alpha], 0);
        let masked = shown.take_update(&palettes, Some(40.0)).unwrap();
        assert!(Arc::ptr_eq(&masked.data, &original.data));
        assert_eq!(masked.lut[alpha], 0);
        assert!(shown.take_update(&palettes, Some(40.0)).is_none());
        let restored = shown.take_update(&palettes, None).unwrap();
        assert_eq!(restored.lut, expected.lut);
        assert_eq!(restored.lut[3], 0, "no-data stays transparent");
        shown.requeue();
        assert!(Arc::ptr_eq(&shown.take_update(&palettes, None).unwrap().data, &original.data));
    }
    let mut fixed = FieldState::default();
    fixed.queue_field_upload(FL::Cape, super::field_upload_indexed(FL::Cape, &grid), initial.gen);
    assert!(fixed.pending.is_some() && fixed.reflectivity_upload.is_none());
}

#[test]
fn distinct_tilts_skips_sails_repeats() {
    // A VCP 212 style list: 0.5 appears three times (SAILS), 0.9 twice (MRLE).
    let els = [0.5, 0.5, 0.9, 0.5, 0.9, 1.3, 1.8, 2.4];
    let picks = distinct_tilts(&els, 4);
    assert_eq!(
        picks,
        vec![0, 2, 5, 6],
        "one index per distinct angle, lowest first"
    );
    let angles: Vec<f32> = picks.iter().map(|&i| els[i]).collect();
    assert_eq!(angles, vec![0.5, 0.9, 1.3, 1.8]);
}

#[test]
fn distinct_tilts_clamps_to_what_exists() {
    assert_eq!(distinct_tilts(&[0.5, 0.5], 4), vec![0]);
    assert!(distinct_tilts(&[], 4).is_empty());
}

#[test]
fn windy_url_puts_latitude_first() {
    // KTLX, zoom 7.4. Windy wants lat,lon — this codebase says (lon, lat) everywhere else,
    // so a swap here would silently send people to the Indian Ocean.
    let u = windy_url("radar", -97.3, 35.4, 7.4);
    assert_eq!(u, "https://www.windy.com/?radar,35.400,-97.300,7");
    // Decimals are mandatory: Windy ignores a whole-number coordinate.
    assert!(windy_url("wind", -97.0, 35.0, 5.0).contains("35.000,-97.000"));
    // Zoom is clamped into Windy's own range rather than passed through.
    assert!(windy_url("wind", 0.0, 0.0, 2.0).ends_with(",3"));
    assert!(windy_url("wind", 0.0, 0.0, 18.9).ends_with(",18"));
}

#[test]
fn glm_flashes_fade_from_white_hot_to_ember() {
    let (fresh, r_fresh) = glm_style(0.0);
    let (old, r_old) = glm_style(900.0);
    assert_eq!(fresh.a(), 255, "a brand-new flash is fully opaque");
    assert!(old.a() < 100, "a 15-minute-old flash is nearly gone");
    assert!(r_fresh > r_old, "newest flashes draw largest");
    // Past the window the style clamps rather than inverting.
    assert_eq!(glm_style(5000.0), glm_style(900.0));
    // And it warms as it ages: green drops faster than red.
    assert!(old.g() < fresh.g() && old.r() <= fresh.r());
}

#[test]
fn categorical_lut_sets_only_listed_slots() {
    let lut = categorical_lut(&[(1, [10, 20, 30]), (7, [200, 40, 40])], 200);
    assert_eq!(lut.len(), 256 * 4);
    // Index 0 clear.
    assert_eq!(&lut[0..4], &[0, 0, 0, 0]);
    // Index 1 set with alpha 200.
    assert_eq!(&lut[4..8], &[10, 20, 30, 200]);
    // Index 7 set.
    assert_eq!(&lut[28..32], &[200, 40, 40, 200]);
    // An unlisted index stays clear.
    assert_eq!(&lut[8..12], &[0, 0, 0, 0]);
}

#[test]
fn ramp_lut_alpha_variants() {
    let opaque = ramp_lut(&[(0.0, [0, 0, 0]), (1.0, [255, 255, 255])]);
    assert_eq!(opaque[255 * 4 + 3], 255, "top index opaque");
    assert_eq!(opaque[3], 0, "index 0 clear");
    let translucent = ramp_lut_a(&[(0.0, [0, 0, 0]), (1.0, [255, 255, 255])], 150);
    assert_eq!(translucent[255 * 4 + 3], 150, "top index uses given alpha");
}

#[test]
fn rgb_upload_marks_direct_color_and_preserves_pixels() {
    let image = wxdata::abi::RgbImage {
        width: 2,
        height: 1,
        pixels: vec![[1, 2, 3, 255], [4, 5, 6, 0]],
        valid_time: chrono::Utc::now(),
        recipe: &wxdata::abi::TRUE_COLOR,
        lon_west: -100.0,
        lon_east: -98.0,
        lat_north: 40.0,
        lat_south: 39.0,
        source_identity: "fixture".into(),
        received_time: None,
    };
    let upload = rgb_upload(&image);
    assert!(upload.rgba);
    assert_eq!(upload.data.as_slice(), [1, 2, 3, 255, 4, 5, 6, 0]);
    assert_eq!(upload.uniform[7], 1.0);
}

#[test]
fn wxtools_layer_palettes_follow_grid_units_and_recolor_resident_frames() {
    use super::FieldState;
    use crate::{colormap, render::FieldLayer as FL, settings::Settings};
    let grid = wxdata::mrms::MrmsField {
        values: vec![30., f32::NAN], nx: 2, ny: 1,
        lon_west: -98., lon_east: -96., lat_north: 35., lat_south: 34.,
        time: chrono::Utc::now(),
    };
    let mut settings = Settings::default();
    assert_eq!(colormap::LAYER_CODES.map(|k| colormap::layer_palettes(k).len()), [5, 5, 3, 7, 3]);
    for layer in [FL::Vil, FL::VilLocal, FL::MrmsVil, FL::EchoTops, FL::MrmsEchoTop18,
        FL::EtopLocal, FL::Mesh, FL::HailMehs, FL::HailSwath] {
        let code = colormap::layer_code(layer).unwrap();
        let mut state = FieldState::default();
        let original = super::field_upload_indexed(layer, &grid);
        state.queue_field_upload(layer, original.clone(), 0);
        for palette in colormap::layer_palettes(code) {
            settings.palettes.insert(code.into(), format!("builtin:{}", palette.name));
            let changed = state.take_field_upload(layer, &settings).unwrap();
            assert!(std::sync::Arc::ptr_eq(&original.data, &changed.data));
            assert_eq!(&changed.lut[..8], &[0; 8]);
            assert_ne!(changed.lut, original.lut);
            assert!(changed.lut.as_chunks::<4>().0.iter().any(|c| c[3] != 0));
            if code == "ET" {
                let (_, (_, hi)) = colormap::layer_palette(layer, &settings).unwrap();
                assert!((21.0..=21.34).contains(&hi));
            }
            assert!(state.take_field_upload(layer, &settings).is_none());
        }
        settings.palettes.remove(code);
        assert_eq!(state.take_field_upload(layer, &settings).unwrap().lut, original.lut);
    }
}
