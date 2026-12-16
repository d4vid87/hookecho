use super::*;

fn point(h: Option<f32>, kt: f32) -> TrackPoint {
    TrackPoint {
        lat: 28.,
        lon: -83.,
        tau: h,
        kt,
        mb: None,
        label: String::new(),
    }
}

#[test]
fn forecast_order_and_missing_values() {
    let points = [
        point(Some(24.), 60.),
        point(Some(0.), 110.),
        point(Some(-6.), 120.),
        point(Some(f32::NAN), 0.),
        point(Some(6.), 115.),
    ];
    assert_eq!(forecasts(&points), vec![&points[4], &points[0]]);
    let dates = [
        point(Some(24.), 60.),
        point(None, 45.),
        point(Some(48.), 30.),
    ];
    assert_eq!(forecasts(&dates), dates.iter().collect::<Vec<_>>());
    assert_eq!(intensity(0.).0, "");
    assert_eq!(intensity(f32::NAN).0, "");
    assert_eq!(intensity(115.).0, "Cat 4");
    assert_eq!(intensity(60.).0, "TS");
}

#[test]
fn regional_track_keeps_early_peak_and_daily_forecasts_clear_of_the_dock() {
    let storm = TropicalStorm {
        id: "example".into(),
        name: "Example".into(),
        classification: "HU".into(),
        lon: -83.85,
        lat: 27.14,
        intensity_kt: 110.,
        pressure_mb: Some(954.),
        points: [
            (-83.03, 27.62, 6., 115.),
            (-82.16, 28.23, 12., 85.),
            (-81.39, 29.03, 18., 60.),
            (-80.8, 30., 24., 50.),
            (-80.19, 31.25, 30., 55.),
            (-79.5, 32.75, 36., 60.),
            (-77.5, 35.45, 48., 60.),
        ]
        .into_iter()
        .map(|(lon, lat, h, w)| TrackPoint {
            lon,
            lat,
            label: "8 AM Thu".into(),
            ..point(Some(h), w)
        })
        .collect(),
        advisory_url: None,
        discussion_url: None,
    };
    let data = TropicalData {
        storms: vec![storm],
        ..Default::default()
    };
    let ctx = egui::Context::default();
    for (size, pitch, dock) in [
        (vec2(1392., 1096.), 0., 65.),
        (vec2(1392., 1096.), 45., 65.),
        (vec2(393., 772.), 0., 150.),
        (vec2(360., 780.), 0., 150.),
    ] {
        let clip = Rect::from_min_size(Pos2::ZERO, size);
        let vp = (size.x, size.y);
        let mut cam = Camera::at_lonlat(-97.51, 35.47, 8.);
        cam.set_orientation(pitch, 0.);
        let storm = &data.storms[0];
        frame_track(&mut cam, storm, vp);
        assert_eq!(cam.pitch_deg, pitch);
        for (lon, lat) in std::iter::once((storm.lon, storm.lat))
            .chain(storm.points.iter().map(|p| (p.lon, p.lat)))
        {
            let (x, y) = cam.world_to_screen(lonlat_to_world(lon, lat), vp);
            assert!(
                clip.contains(pos2(x, y)) && y < size.y - dock,
                "{size:?} {x} {y}"
            );
        }
        let output = ctx.run_ui(Default::default(), |ui| {
            let mut bounds = vec![Rect::from_min_size(
                pos2(0., size.y - dock),
                vec2(size.x, dock),
            )];
            draw(
                ui.painter(),
                &data,
                clip,
                cam,
                &PriorityRules::default(),
                &mut bounds,
                None,
            );
            for (i, label) in bounds
                .iter()
                .enumerate()
                .skip(1)
                .filter(|(_, r)| r.width() > 50.)
            {
                assert!(clip.contains_rect(*label));
                assert!(!bounds[..i].iter().any(|r| r.intersects(*label)));
            }
        });
        let text: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| {
                if let Shape::Text(t) = &s.shape {
                    Some(t.galley.text())
                } else {
                    None
                }
            })
            .collect();
        assert!(!text.contains(&"8 AM Thu"));
        for expected in [
            "Example",
            "Cat 3",
            "127 mph   ·   954 mb",
            "+6 h",
            "Cat 4",
            "+24 h",
            "+48 h",
        ] {
            assert!(
                text.contains(&expected),
                "missing {expected} at {size:?}, pitch {pitch}: {text:?}"
            );
        }
    }
}

#[test]
fn track_time_and_wind_details_use_the_feed_and_selected_units() {
    let ctx = egui::Context::default();
    for (hour, focused, unit, time, wind) in [
        (Some(12.), false, 0, "+12 h", "104 mph"),
        (
            Some(12.),
            true,
            0,
            "8 AM Thu  ·  +12 h",
            "104 mph  ·  90 kt  ·  970 mb",
        ),
        (Some(12.), true, 2, "8 AM Thu  ·  +12 h", "90 kt  ·  970 mb"),
        (None, false, 1, "8 AM Thu", "167 km/h"),
    ] {
        let p = TrackPoint {
            label: "8 AM Thu".into(),
            mb: Some(970.),
            ..point(hour, 90.)
        };
        let rules = PriorityRules {
            track_speed_unit: unit,
            ..Default::default()
        };
        let out = ctx.run_ui(Default::default(), |ui| {
            let safe = Rect::from_min_size(Pos2::ZERO, vec2(1100., 300.));
            let mut layout = Layout {
                safe,
                occupied: &mut vec![],
                segments: &[],
            };
            assert!(forecast(
                ui.painter(),
                &p,
                safe.center(),
                &rules,
                focused,
                &mut layout
            ));
        });
        for expected in [time, wind, "Cat 2"] {
            assert!(
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == expected)),
                "missing {expected}"
            );
        }
    }
}

#[test]
fn diagonal_track_can_move_the_peak_label_clear_of_the_next_segment_on_a_phone() {
    // Screen geometry from Show Example on map in the touch browser test.
    let ctx = egui::Context::default();
    let _ = ctx.run_ui(Default::default(), |ui| {
        let at = pos2(120., 603.);
        let mut occupied = vec![Rect::from_min_max(pos2(175., 631.), pos2(325., 690.))];
        let mut layout = Layout {
            safe: Rect::from_min_max(pos2(16., 16.), pos2(377., 704.)),
            occupied: &mut occupied,
            segments: &[
                [pos2(70., 660.), at],
                [at, pos2(171., 546.)],
                [pos2(171., 546.), pos2(221., 431.)],
            ],
        };
        assert!(forecast(
            ui.painter(),
            &point(Some(6.), 100.),
            at,
            &PriorityRules::default(),
            false,
            &mut layout
        ));
        let label = occupied[1];
        assert!(label.left() > at.x && label.width() > 130., "{label:?}");
        assert!(!label.intersects(occupied[0]));
    });
}

#[test]
fn hover_falls_back_to_a_compact_label() {
    let ctx = egui::Context::default();
    let _ = ctx.run_ui(Default::default(), |ui| {
        let safe = Rect::from_min_size(Pos2::ZERO, vec2(230., 60.));
        let mut occupied = vec![];
        let mut layout = Layout {
            safe,
            occupied: &mut occupied,
            segments: &[],
        };
        let p = TrackPoint {
            mb: Some(970.),
            label: "8 AM Thu".into(),
            ..point(Some(24.), 90.)
        };
        assert!(forecast(
            ui.painter(),
            &p,
            pos2(14., 30.),
            &PriorityRules::default(),
            true,
            &mut layout
        ));
        assert_eq!(occupied.len(), 1);
        assert!(safe.contains_rect(occupied[0]));
    });
}
