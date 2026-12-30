//! Only presentation preferences. Fixed slots bound storage and keep desktop
//! profiles, GPS, weather and the current Compass tab out of layout edits.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Layout {
    pub dock: bool,
    pub left: bool,
    pub large: bool,
    pub scale: u8,
    pub playback_first: bool,
    pub tools: [usize; 20],
    pub shortcuts: [usize; 3],
    pub camera_right: bool,
    pub field_side: u8,
    pub field_size: u8,
    pub tabs: [usize; 5],
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            dock: false,
            left: false,
            large: false,
            scale: 0,
            playback_first: false,
            tools: std::array::from_fn(|i| i),
            shortcuts: [0, 1, 2],
            camera_right: false,
            field_side: 0,
            field_size: 0,
            tabs: [0, 1, 2, 3, 4],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Profiles {
    version: u8,
    // Portrait, landscape pairs for Phone, Tablet, and desktop Compass/3D.
    pub slots: [Layout; 6],
}
impl Default for Profiles {
    fn default() -> Self {
        Self {
            version: 1,
            slots: [Layout::default(); 6],
        }
    }
}

impl Profiles {
    pub fn empty(&self) -> bool {
        self == &Self::default()
    }
    pub fn read<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(d)?;
        let mut p = Self::default();
        let Some(slots) = value.get("slots").and_then(|v| v.as_array()) else {
            return Ok(p);
        };
        if value.get("version").and_then(|v| v.as_u64()) != Some(1) || slots.len() != p.slots.len()
        {
            return Ok(p);
        }
        // Decode independently so a malformed value cannot erase other devices.
        for (l, raw) in p.slots.iter_mut().zip(slots) {
            *l = Layout::deserialize(raw).unwrap_or_default();
            if l.scale > 2
                || l.field_side > 3
                || l.field_size > 2
                || !(0..l.tools.len()).all(|i| l.tools.contains(&i))
                || !(0..5).all(|i| l.tabs.contains(&i))
                || !(0..3).all(|i| l.shortcuts.contains(&i))
            {
                *l = Layout::default();
            }
        }
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    #[test]
    fn touch_layout_is_local_and_bad_order_recovers_only_one_orientation() {
        let mut s = Settings::default();
        let mut v = serde_json::to_value(&s).unwrap();
        assert!(v.get("touch_layout").is_none());
        s.touch_layout.slots[1].tabs.swap(0, 4);
        s.touch_layout.slots[0].left = true;
        v = serde_json::to_value(&s).unwrap();
        let restored: Settings = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(restored.touch_layout, s.touch_layout);
        v["touch_layout"]["slots"][0]["shortcuts"] = serde_json::json!([0, 0, 99]);
        let restored: Settings = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(restored.touch_layout.slots[0], Layout::default());
        assert_eq!(restored.touch_layout.slots[1], s.touch_layout.slots[1]);
        v["touch_layout"]["slots"][0]["shortcuts"] = serde_json::json!([-1, 1, 2]);
        let restored: Settings = serde_json::from_value(v.clone()).unwrap();
        s.touch_layout.slots[0] = Layout::default();
        assert_eq!(restored.touch_layout, s.touch_layout);
        v["touch_layout"]["version"] = 2.into();
        let restored: Settings = serde_json::from_value(v).unwrap();
        assert!(restored.touch_layout.empty());
        assert_eq!(restored.radar_layout, s.radar_layout);
        assert_eq!(restored.colorway, s.colorway);
    }
}
