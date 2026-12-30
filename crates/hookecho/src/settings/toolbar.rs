//! Studio pins are shared across desktop layouts. Retain the original bar
//! settings so profiles still round-trip through older clients.
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolbarKey {
    Radar,
    National,
    Analysis,
    Controls,
    Detail,
    Previous,
    Play,
    Next,
    Rain,
    Velocity,
    Mrms,
    Spc,
    Day,
    Live,
    Layers,
    Forecast,
    Places,
    Colors,
    MapTools,
    Field,
    #[cfg(target_arch = "wasm32")]
    Broadcast,
}

impl ToolbarKey {
    pub const PINNABLE: [Self; 9 + cfg!(target_arch = "wasm32") as usize] = [
        Self::Layers,
        Self::Forecast,
        Self::Places,
        Self::MapTools,
        Self::Colors,
        Self::Controls,
        Self::Mrms,
        Self::Spc,
        Self::Field,
        #[cfg(target_arch = "wasm32")]
        Self::Broadcast,
    ];
    // Studio keeps the leftmost shortcuts visible when space is limited.
    pub const DEFAULT_PINS: [Self; 9 + cfg!(target_arch = "wasm32") as usize] = [
        Self::Layers,
        Self::Mrms,
        Self::Spc,
        Self::Places,
        Self::Colors,
        Self::Forecast,
        Self::Controls,
        Self::MapTools,
        Self::Field,
        #[cfg(target_arch = "wasm32")]
        Self::Broadcast,
    ];

    // Legacy bottom bar only. Field mode is a Studio shortcut.
    pub const ALL: [Self; 19] = [
        Self::Radar,
        Self::National,
        Self::Analysis,
        Self::Controls,
        Self::Detail,
        Self::Previous,
        Self::Play,
        Self::Next,
        Self::Rain,
        Self::Velocity,
        Self::Mrms,
        Self::Spc,
        Self::Day,
        Self::Live,
        Self::Layers,
        Self::Forecast,
        Self::Places,
        Self::Colors,
        Self::MapTools,
    ];
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolbarPrefs {
    #[serde(default, deserialize_with = "super::tool_library::Library::read", skip_serializing_if = "super::tool_library::Library::empty")]
    pub(crate) library: super::tool_library::Library,
    #[serde(deserialize_with = "read_pins")]
    pub pins: Vec<ToolbarKey>,
    // Older browser profiles saved the entire ribbon, including the default pins.
    #[cfg(target_arch = "wasm32")]
    #[serde(default)]
    pub(crate) broadcast_seen: bool,
    pub hidden: bool,
    #[serde(deserialize_with = "read_order")]
    pub order: Vec<ToolbarKey>,
    #[serde(deserialize_with = "read_keys")]
    pub disabled: Vec<ToolbarKey>,
}

impl Default for ToolbarPrefs {
    fn default() -> Self {
        Self {
            pins: ToolbarKey::DEFAULT_PINS.to_vec(),
            library: Default::default(),
            #[cfg(target_arch = "wasm32")]
            broadcast_seen: true,
            hidden: false,
            order: ToolbarKey::ALL.to_vec(),
            disabled: Vec::new(),
        }
    }
}

// Ignore individual retired or unknown keys without losing the rest of a saved bar.
fn read_keys<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<ToolbarKey>, D::Error> {
    let mut keys = Vec::new();
    if let serde_json::Value::Array(values) = serde_json::Value::deserialize(de)? {
        for key in values
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
        {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    Ok(keys)
}

fn read_pins<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<ToolbarKey>, D::Error> {
    let mut pins = read_keys(de)?;
    pins.retain(|key| ToolbarKey::PINNABLE.contains(key));
    Ok(pins)
}

fn read_order<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<ToolbarKey>, D::Error> {
    let mut order = read_keys(de)?;
    // Controls introduced after this profile was saved remain accessible.
    for key in ToolbarKey::ALL {
        if !order.contains(&key) {
            order.push(key);
        }
    }
    Ok(order)
}

impl ToolbarPrefs {
    pub fn enabled(&self, key: ToolbarKey) -> bool {
        !self.disabled.contains(&key)
    }

    pub fn set_enabled(&mut self, key: ToolbarKey, on: bool) {
        if on {
            self.disabled.retain(|k| *k != key);
        } else if self.enabled(key) {
            self.disabled.push(key);
        }
    }

    /// Both indices refer to the full order, including disabled controls.
    pub fn move_to(&mut self, from: usize, to: usize) {
        if from != to && from < self.order.len() && to < self.order.len() {
            let key = self.order.remove(from);
            self.order.insert(to, key);
        }
    }

    pub fn is_standard(&self) -> bool {
        self.disabled.is_empty() && self.order == ToolbarKey::ALL
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ToolbarKey::*;

    #[test]
    fn studio_defaults_to_all_shortcuts_in_display_order() {
        let prefs = ToolbarPrefs::default();
        assert_eq!(
            prefs.pins,
            [Layers, Mrms, Spc, Places, Colors, Forecast, Controls, MapTools, Field,
                #[cfg(target_arch = "wasm32")]
                Broadcast]
        );
        assert!(ToolbarKey::PINNABLE.iter().all(|key| prefs.pins.contains(key)));
        assert!(!ToolbarKey::ALL.contains(&Field));
    }

    #[test]
    fn studio_pins_are_unique_and_independent_of_legacy_navigation() {
        let old: ToolbarPrefs = serde_json::from_str(r#"{"hidden":true}"#).unwrap();
        assert_eq!(old.pins, ToolbarKey::DEFAULT_PINS);
        let saved: ToolbarPrefs =
            serde_json::from_str(r#"{"pins":["Layers","Forecast"]}"#).unwrap();
        assert_eq!(saved.pins, [Layers, Forecast]);
        let prefs: ToolbarPrefs = serde_json::from_str(
            r#"{"pins":["Unknown","Places","Play","Places","MapTools","Colors","Forecast"]}"#,
        )
        .unwrap();
        assert_eq!(prefs.pins, [Places, MapTools, Colors, Forecast]);
        let all = ToolbarPrefs {
            pins: ToolbarKey::PINNABLE.into_iter().rev().collect(),
            ..ToolbarPrefs::default()
        };
        let saved = serde_json::to_string(&all).unwrap();
        assert_eq!(serde_json::from_str::<ToolbarPrefs>(&saved).unwrap(), all);
        let empty: ToolbarPrefs = serde_json::from_str(r#"{"pins":[]}"#).unwrap();
        assert!(empty.pins.is_empty());
    }

    #[test]
    fn older_settings_get_the_complete_visible_bar() {
        let old: crate::settings::Settings =
            serde_json::from_str(r#"{"setup_done":true}"#).unwrap();
        assert!(old.setup_done);
        assert!(old.toolbar.is_standard());
        assert!(!old.toolbar.hidden);
        let hidden: ToolbarPrefs = serde_json::from_str(r#"{"hidden":true}"#).unwrap();
        assert!(hidden.hidden && hidden.is_standard());
    }

    #[test]
    fn partial_orders_preserve_known_keys_once_and_append_missing_tools() {
        let prefs: ToolbarPrefs = serde_json::from_str(
            r#"{"order":["Places","Unknown","Places",null,"Radar"],
                "disabled":["MapTools","Unknown",3,"MapTools"]}"#,
        )
        .unwrap();
        assert_eq!(&prefs.order[..3], &[Places, Radar, National]);
        assert_eq!(prefs.order.len(), ToolbarKey::ALL.len());
        assert!(ToolbarKey::ALL.iter().all(|key| prefs.order.contains(key)));
        assert_eq!(prefs.disabled, [MapTools]);
    }

    #[test]
    fn hiding_the_whole_bar_preserves_button_choices_and_order() {
        let mut prefs = ToolbarPrefs::default();
        prefs.set_enabled(Controls, false);
        prefs.set_enabled(Controls, false);
        assert_eq!(prefs.disabled, [Controls]);
        assert!(!prefs.is_standard());
        prefs.move_to(0, 3);
        assert_eq!(&prefs.order[..4], &[National, Analysis, Controls, Radar]);
        prefs.hidden = true;
        let json = serde_json::to_string(&prefs).unwrap();
        let mut restored: ToolbarPrefs = serde_json::from_str(&json).unwrap();
        assert_eq!(restored, prefs);
        restored.hidden = false;
        assert!(!restored.enabled(Controls));
        restored.set_enabled(Controls, true);
        assert!(!restored.is_standard());
        restored.move_to(3, 0);
        assert_eq!(restored, ToolbarPrefs::default());
    }
}
