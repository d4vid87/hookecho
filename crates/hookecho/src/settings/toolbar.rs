//! Bottom bar preferences are shared across layouts. Mode-specific controls
//! keep their positions while absent from the active radar view.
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
}

impl ToolbarKey {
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
    pub hidden: bool,
    #[serde(deserialize_with = "read_order")]
    pub order: Vec<ToolbarKey>,
    #[serde(deserialize_with = "read_keys")]
    pub disabled: Vec<ToolbarKey>,
}

impl Default for ToolbarPrefs {
    fn default() -> Self {
        Self {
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
