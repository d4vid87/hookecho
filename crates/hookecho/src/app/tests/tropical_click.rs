#[test]
fn imported_overlays_replace_live_choices_and_survive_the_save_sweep() {
    use super::OverlayToggle as T;
    let imported = vec!["Metar".into(), "FutureLayer".into(), "LinkCameras".into()];
    let persisted: Vec<_> = T::ALL.into_iter()
        .filter(|toggle| toggle.restored(Some(&imported)) == Some(true))
        .map(T::slug).collect();
    assert!(persisted.contains(&"Metar".into()));
    assert!(persisted.contains(&"Tropical".into()));
    assert!(!persisted.contains(&"Alerts".into()));
    assert!(!persisted.contains(&"LinkCameras".into()));
    for toggle in T::ALL {
        assert_eq!(toggle.restored(Some(&imported)), toggle.restored(Some(&persisted)));
    }
    assert_eq!(T::Alerts.restored(None), Some(true));
    assert_eq!(T::Alerts.restored(Some(&[])), Some(false));
    assert_eq!(T::Metar.restored(None), Some(false));
    assert_eq!(T::Tropical.restored(Some(&[])), Some(true));
    assert_eq!(T::LinkCameras.restored(Some(&imported)), None);
}

#[test]
fn tropical_survives_saved_layouts_and_toggle_actions() {
    use super::OverlayToggle as T;
    for saved in [vec![], vec![T::Alerts], vec![T::Tropical]] {
        assert!(T::Tropical.enabled(saved.contains(&T::Tropical)));
        assert_eq!(T::Alerts.enabled(saved.contains(&T::Alerts)), saved.contains(&T::Alerts));
    }
    let on = T::Tropical.enabled(true);
    assert!(T::Tropical.enabled(!on), "toggle actions must not disable tropical");
    assert!(!T::Alerts.enabled(false), "other overlays remain toggleable");
}

use super::nearest_tropical_id;
use wxdata::tropical::TropicalStorm;

fn storm(id: &str, lon: f64, lat: f64) -> TropicalStorm {
    TropicalStorm {
        id: id.into(),
        name: id.into(),
        classification: "TS".into(),
        intensity_kt: 35.0,
        lat,
        lon,
        pressure_mb: None,
        points: Vec::new(),
        advisory_url: None,
        discussion_url: None,
    }
}

#[test]
fn cone_click_selects_the_nearest_active_storm() {
    let storms = [storm("near", -115.0, 20.0), storm("far", -80.0, 30.0)];
    assert_eq!(
        nearest_tropical_id(&storms, -114.0, 21.0).as_deref(),
        Some("near")
    );
}
