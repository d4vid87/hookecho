//! Desktop panel placements and source slots only. No scene, permission or weather preferences.
use serde::{Deserialize, Serialize};
pub(crate) mod dock;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Placement {
    /// Fraction of the remaining travel after subtracting the control size.
    pub at: [f32; 2],
    pub scale: f32,
}

/// Fractions and visual slots only. The index in the view array remains the pane ID.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Grid {
    pub rows: bool,
    pub shares: [u8; 3],
    pub order: [u8; 4],
    pub vertical_scale: [bool; 4],
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            rows: false,
            shares: [50; 3],
            order: [0, 1, 2, 3],
            vertical_scale: [false; 4],
        }
    }
}

impl Grid {
    fn valid(self, n: usize) -> bool {
        self.shares.iter().all(|v| (15..=85).contains(v))
            && (0..n as u8).all(|i| self.order[..n].contains(&i))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Host {
    pub at: [f32; 2],
    pub size: [u16; 2],
}

impl Host {
    pub const NATIONAL: Self = Self {
        at: [0., 0.],
        size: [340, 620],
    };
    pub const CHART: Self = Self {
        at: [0., 1.],
        size: [474, 366],
    };
    fn valid(self) -> bool {
        self.at.iter().all(|v| (0.0..=1.0).contains(v))
            && self.size.iter().all(|v| (180..=4096).contains(v))
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub(crate) enum Chart {
    #[default]
    Profile,
    History,
    Section,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Charts {
    pub host: Host,
    pub tab: Chart,
    pub pane: Option<u8>,
}
impl Default for Charts {
    fn default() -> Self {
        Self {
            host: Host::CHART,
            tab: Chart::Profile,
            pane: None,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Layout {
    // None delegates to the original renderer, including toolbar folding.
    pub station: Option<Placement>,
    pub legend: Option<Placement>,
    pub playback: Option<Placement>,
    pub warnings: Option<Placement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dual: Option<Grid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quad: Option<Grid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub national: Option<Host>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charts: Option<Charts>,
}

/// The native shell and browser dock store their layouts independently.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub(crate) enum Factory {
    #[default]
    #[serde(alias = "focus")]
    OpenSky,
    #[serde(alias = "station")]
    Station,
    #[serde(alias = "watch")]
    Watch,
    #[serde(alias = "compare")]
    Compare,
    #[serde(alias = "replay")]
    Replay,
    #[serde(alias = "field")]
    Field,
    #[serde(alias = "layers")]
    Layers,
    #[serde(alias = "volume")]
    Volume,
    #[serde(alias = "forecast")]
    Forecast,
    #[serde(alias = "wide")]
    Wide,
    Inset,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Profiles {
    version: u8,
    #[serde(default, skip_serializing_if = "Factory::implicit")]
    pub factory: Factory,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub docks: std::collections::BTreeMap<Factory, dock::Dock>,
    pub active: Option<String>,
    pub saved: std::collections::BTreeMap<String, Layout>,
}

impl Default for Profiles {
    fn default() -> Self {
        Self {
            version: 1,
            factory: Factory::default(),
            docks: Default::default(),
            active: None,
            saved: Default::default(),
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct Template {
    pub id: Factory,
    pub name: String,
    pub hint: String,
    pub diagram: Vec<[f32; 4]>,
    pub tiles: Vec<Tile>,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Tab {
    Map,
    Views,
    Station,
    Products,
    Tools,
    Scale,
    Playback,
    Events,
    Compare,
    #[serde(rename = "Field tools")]
    FieldTools,
    Structure,
    History,
    Charts,
    #[serde(rename = "Model time")]
    ModelTime,
    Bulletin,
    Colors,
    Reports,
    Warnings,
    Places,
    Forecast,
    Layers,
    Pin,
}

#[derive(Deserialize)]
pub(crate) struct Tile {
    pub weight: f32,
    #[serde(default)]
    pub tabs: Vec<Tab>,
    #[serde(default)]
    pub split: Vec<Tile>,
}

impl Tile {
    pub fn contains_map(&self) -> bool {
        self.tabs.contains(&Tab::Map) || self.split.iter().any(Self::contains_map)
    }
}

// Web and phone builds have their own shell. Avoid embedding the catalog twice.
pub(crate) fn templates() -> &'static [Template] {
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    {
        static CATALOG: std::sync::LazyLock<Vec<Template>> = std::sync::LazyLock::new(|| {
            serde_json::from_str(include_str!("../../data/radar-layouts.json"))
                .expect("invalid bundled desktop layout catalog")
        });
        &CATALOG
    }
    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
    &[]
}

impl Factory {
    pub const NATIVE: bool = cfg!(not(any(target_arch = "wasm32", target_os = "android")));

    // Preserve the original profile format on web and mobile. Only an
    // explicit choice of the alternate desktop layout needs storage.
    fn implicit(&self) -> bool {
        !Self::NATIVE || *self == Self::default()
    }

    pub fn reserved(name: &str) -> bool {
        name.eq_ignore_ascii_case("Midnight")
            || templates()
                .iter()
                .any(|t| t.name.eq_ignore_ascii_case(name))
    }
}
pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && !name.eq_ignore_ascii_case("Inset")
        && !name.contains(char::is_control)
        && name.chars().count() <= 32
}

impl Profiles {
    pub fn template(&self) -> Option<&'static Template> {
        if self.active.is_some() {
            return None;
        }
        templates().iter().find(|t| t.id == self.factory)
    }

    pub fn current(&self) -> Layout {
        self.active
            .as_ref()
            .and_then(|k| self.saved.get(k))
            .copied()
            .unwrap_or_default()
    }

    // Older installations allowed a personal layout named Midnight.
    // Keep its key on disk, but reserve the factory name for new saves.
    pub fn can_save_as(&self, name: &str) -> bool {
        self.saved.len() < 64
            && valid_name(name)
            && !Factory::reserved(name)
            && !self.saved.keys().any(|key| key.eq_ignore_ascii_case(name))
    }

    pub fn is_empty(&self) -> bool {
        self.saved.is_empty() && self.docks.is_empty() && self.factory.implicit()
    }

    // A damaged or future profile must never discard the user's other settings.
    pub fn read<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // A single malformed entry (including an unknown chart type) must
        // not prevent recovery of the other saved layouts.
        let value = serde_json::Value::deserialize(d)?;
        let Some(saved) = value["saved"].as_object() else {
            return Ok(Self::default());
        };
        if value["version"].as_u64() != Some(1) || saved.len() > 64 {
            return Ok(Self::default());
        }
        let mut profiles = Self {
            factory: Factory::deserialize(&value["factory"]).unwrap_or_default(),
            ..Self::default()
        };
        if let Some(docks) = value["docks"].as_object() {
            for (name, entry) in docks {
                if let (Ok(id), Ok(dock)) = (
                    Factory::deserialize(serde_json::Value::String(name.clone())),
                    dock::Dock::deserialize(entry),
                ) {
                    if templates().iter().any(|t| t.id == id) && dock.valid() {
                        profiles.docks.insert(id, dock);
                    }
                }
            }
        }
        for (name, entry) in saved {
            if let Ok(layout) = Layout::deserialize(entry) {
                profiles.saved.insert(name.clone(), layout);
            }
        }
        profiles.saved.retain(|name, l| {
            valid_name(name)
                && l.dual.is_none_or(|g| g.valid(2))
                && l.quad.is_none_or(|g| g.valid(4))
                && l.national.is_none_or(Host::valid)
                && l.charts
                    .is_none_or(|c| c.host.valid() && c.pane.is_none_or(|i| i < 4))
                && [l.station, l.legend, l.playback, l.warnings]
                    .into_iter()
                    .flatten()
                    .all(|p| {
                        (0.8..=1.5).contains(&p.scale)
                            && p.at.iter().all(|v| (0.0..=1.0).contains(v))
                    })
        });
        profiles.active = value["active"]
            .as_str()
            .filter(|name| profiles.saved.contains_key(*name))
            .map(str::to_owned);
        Ok(profiles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    #[test]
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    fn native_factory_defaults_to_open_sky_and_respects_saved_choices() {
        let mut prefs = Settings::default();
        assert_eq!(prefs.theme, crate::settings::Theme::Midnight);
        assert_eq!(prefs.colorway, crate::workspace_style::Colorway::Midnight);
        assert_eq!(prefs.radar_layout.template().unwrap().id, Factory::OpenSky);
        assert!(!prefs.radar_layout.can_save_as("OPEN SKY"));
        let restored: Settings = serde_json::from_str(r#"{"setup_done":true}"#).unwrap();
        assert_eq!(
            restored.radar_layout.template().unwrap().id,
            Factory::OpenSky
        );
        let legacy: Settings = serde_json::from_str(
            r#"{"colorway":"Dusk","radar_layout":{"version":1,"active":"Desk","saved":{"Desk":{}}}}"#,
        ).unwrap();
        assert!(legacy.radar_layout.template().is_none());
        assert_eq!(legacy.colorway, crate::workspace_style::Colorway::Dusk);
        prefs.radar_layout.factory = Factory::Inset;
        let restored: Settings =
            serde_json::from_value(serde_json::to_value(prefs).unwrap()).unwrap();
        assert!(restored.radar_layout.template().is_none());
        assert_eq!(restored.radar_layout.factory, Factory::Inset);
    }

    #[test]
    fn personal_layout_round_trip_keeps_the_legacy_profile_shape() {
        let prefs: Settings = serde_json::from_str(
            r#"{"radar_layout":{"version":1,"active":"Dallas","saved":{"Dallas":{}}}}"#,
        )
        .unwrap();
        let saved = serde_json::to_value(prefs).unwrap();
        let profile = &saved["radar_layout"];
        assert_eq!(profile["active"], "Dallas");
        assert!(profile["saved"]["Dallas"].is_object());
        assert!(profile.get("factory").is_none());
    }

    #[test]
    fn damaged_layout_keeps_station_and_restores_default() {
        for corrupt in [
            "false",
            r#"{"version":9,"active":"test","saved":{}}"#,
            r#"{"version":1,"active":"test","saved":{"test":{"legend":{"scale":2,"at":[0,0]}}}}"#,
        ] {
            let prefs: Settings = serde_json::from_str(&format!(
                r#"{{"default_site":"KFWS","radar_layout":{corrupt}}}"#
            ))
            .unwrap();
            assert_eq!(prefs.default_site, "KFWS");
            assert_eq!(prefs.radar_layout, Profiles::default());
        }
    }
    #[test]
    fn factory_is_implicit_and_invalid_selection_keeps_other_layouts() {
        assert!(serde_json::to_value(Settings::default())
            .unwrap()
            .get("radar_layout")
            .is_none());
        let settings: Settings = serde_json::from_str(
            r#"{"radar_layout":{
            "version":1,"active":"Broken","saved":{
                "Broken":{"station":{"at":[1.01,0],"scale":1}},
                "Desk":{"legend":{"at":[0,1],"scale":0.8},"playback":{"at":[1,0],"scale":1.5}}
            }
        }}"#,
        )
        .unwrap();
        let profiles = settings.radar_layout;
        assert!(profiles.active.is_none());
        assert_eq!(profiles.current(), Layout::default());
        assert_eq!(profiles.saved.len(), 1);
        assert_eq!(profiles.saved["Desk"].legend.unwrap().scale, 0.8);
        assert_eq!(profiles.saved["Desk"].playback.unwrap().scale, 1.5);
    }
    #[test]
    fn malformed_sibling_does_not_erase_a_legacy_midnight_copy() {
        let mut settings: Settings = serde_json::from_str(
            r#"{"default_site":"KFWS",
            "radar_layout":{"version":1,"active":"Midnight","saved":{
                "bad":{"charts":{"tab":"future"}},
                "Midnight":{"station":{"scale":1.1,"at":[0,0]}}
            }}}"#,
        )
        .unwrap();
        assert_eq!(settings.default_site, "KFWS");
        let profiles = &mut settings.radar_layout;
        assert_eq!(profiles.saved.len(), 1);
        assert_eq!(profiles.current().station.unwrap().scale, 1.1);
        profiles.active = None;
        assert_eq!(profiles.current(), Layout::default());
        assert!(profiles.saved.contains_key("Midnight"));
        assert!(!Profiles::default().can_save_as("mIDnight"));
        assert!(profiles.can_save_as("Studio"));
    }

    #[test]
    fn named_layout_round_trip() {
        let mut settings = Settings::default();
        let p = Placement {
            at: [0.5, 1.],
            scale: 1.25,
        };
        let l = Layout {
            playback: Some(p),
            ..Default::default()
        };
        settings.radar_layout.saved.insert("Storm".into(), l);
        settings.radar_layout.active = Some("Storm".into());
        let decoded: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(decoded.radar_layout.current(), l);
        assert!(!valid_name("inSET"));
    }

    #[test]
    fn split_and_chart_profiles_round_trip_without_poisoning_older_profiles() {
        let mut p = Profiles {
            active: Some("My grid".into()),
            ..Default::default()
        };
        let l = Layout {
            dual: Some(Grid {
                order: [1, 0, 2, 3],
                shares: [65, 50, 50],
                vertical_scale: [true, false, false, false],
                ..Default::default()
            }),
            quad: Some(Grid {
                rows: true,
                ..Default::default()
            }),
            charts: Some(Charts {
                tab: Chart::History,
                pane: Some(1),
                ..Default::default()
            }),
            national: Some(Host::NATIONAL),
            ..Default::default()
        };
        p.saved.insert("My grid".into(), l);
        p.saved.insert("Old layout".into(), Layout::default());
        let mut value = serde_json::to_value(&p).unwrap();
        assert!(value["saved"]["Old layout"].get("dual").is_none());
        for (key, path, bad) in [
            ("dual", "order", serde_json::json!([0, 2, 1, 3])),
            ("quad", "order", serde_json::json!([3, 2, 3, 0])),
            ("quad", "shares", serde_json::json!([1, 90, 58])),
            ("charts", "pane", serde_json::json!(4)),
            ("national", "size", serde_json::json!([65535, 310])),
        ] {
            let mut broken = serde_json::to_value(l).unwrap();
            broken[key][path] = bad;
            value["saved"][key] = broken;
            assert_eq!(Profiles::read(value.clone()).unwrap(), p);
        }
    }
}
