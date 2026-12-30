//! Desktop shortcut sets. An absent selection always uses the original Midnight pins.
//! Only command identifiers are persisted. Labels and actions belong to the running app.
use serde::{Deserialize, Deserializer, Serialize};

pub(crate) const SETS: usize = 12;
pub(crate) const TABS: usize = 8;
pub(crate) const PINS: usize = 32;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Library {
    pub sets: Vec<ToolSet>,
    pub active: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ToolSet {
    pub name: String,
    pub tabs: Vec<Tab>,
    pub active: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Tab {
    pub name: String,
    pub items: Vec<String>,
}

fn unique<'a>(names: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = std::collections::HashSet::new();
    names.into_iter().all(|s| {
        !s.trim().is_empty()
            && s.trim() == s
            && s.chars().count() <= 24
            && !s.chars().any(char::is_control)
            && seen.insert(s.to_lowercase())
    })
}

impl Library {
    pub fn read<'de, D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(de)?;
        Ok(serde_json::from_value::<Self>(value)
            .ok()
            .filter(Self::valid)
            .unwrap_or_default())
    }
    pub fn empty(&self) -> bool {
        self.sets.is_empty()
    }
    pub fn current(&self) -> Option<&ToolSet> {
        self.sets.get(self.active?)
    }
    pub fn current_mut(&mut self) -> Option<&mut ToolSet> {
        self.sets.get_mut(self.active?)
    }
    pub fn valid(&self) -> bool {
        self.sets.len() <= SETS
            && self.active.is_none_or(|i| i < self.sets.len())
            && unique(std::iter::once("Midnight").chain(self.sets.iter().map(|s| s.name.as_str())))
            && self.sets.iter().all(|s| {
                s.tabs.len() <= TABS
                    && s.active < s.tabs.len()
                    && unique(s.tabs.iter().map(|t| t.name.as_str()))
                    && s.tabs.iter().all(|t| {
                        t.items.len() <= PINS
                            && t.items.iter().enumerate().all(|(i, k)| {
                                !k.is_empty()
                                    && k.len() <= 96
                                    && !k.chars().any(char::is_control)
                                    && !t.items[..i].contains(k)
                            })
                    })
            })
    }
    pub fn create(&mut self, items: Vec<String>) {
        if self.sets.len() >= SETS {
            return;
        }
        let name = unused("My tools", |n| {
            self.sets.iter().any(|s| s.name.eq_ignore_ascii_case(n))
        });
        self.active = Some(self.sets.len());
        self.sets.push(ToolSet {
            name,
            tabs: vec![Tab {
                name: "Main".into(),
                items,
            }],
            active: 0,
        });
    }
}
fn unused(base: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut name = base.to_owned();
    for i in 2.. {
        if !taken(&name) {
            break;
        }
        name = format!("{base} {i}");
    }
    name
}
impl ToolSet {
    pub fn add_tab(&mut self) {
        if self.tabs.len() >= TABS {
            return;
        }
        let name = unused("Tab", |n| {
            self.tabs.iter().any(|t| t.name.eq_ignore_ascii_case(n))
        });
        self.active = self.tabs.len();
        self.tabs.push(Tab {
            name,
            items: vec![],
        });
    }
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }
    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }
    pub fn move_pin(&mut self, i: usize, delta: isize) -> usize {
        let items = &mut self.tab_mut().items;
        let j = i.saturating_add_signed(delta);
        if i >= items.len() || j >= items.len() {
            return i;
        }
        let pin = items.remove(i);
        items.insert(j, pin);
        j
    }
    pub fn transfer(&mut self, i: usize, target: usize) -> bool {
        let Some(pin) = self.tab().items.get(i) else {
            return false;
        };
        let Some(dest) = self.tabs.get(target) else {
            return false;
        };
        if dest.items.len() >= PINS || dest.items.contains(pin) {
            return false;
        }
        let pin = self.tab_mut().items.remove(i);
        self.active = target;
        self.tab_mut().items.push(pin);
        true
    }
    pub fn move_tab(&mut self, delta: isize) {
        let j = self.active.saturating_add_signed(delta);
        if j < self.tabs.len() {
            let tab = self.tabs.remove(self.active);
            self.tabs.insert(j, tab);
            self.active = j;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{ToolbarKey, ToolbarPrefs};

    #[test]
    fn midnight_and_legacy_pins_are_independent_of_sets() {
        let mut prefs: ToolbarPrefs =
            serde_json::from_str(r#"{"pins":["Field","Layers"]}"#).unwrap();
        assert!(prefs.library.current().is_none());
        assert!(serde_json::to_value(&prefs)
            .unwrap()
            .get("library")
            .is_none());
        prefs
            .library
            .create(vec!["tool.Field".into(), "future.tool".into()]);
        prefs.library.create(vec![]);
        assert!(prefs.library.current().unwrap().tab().items.is_empty());
        let saved = serde_json::to_vec(&prefs).unwrap();
        let mut loaded: ToolbarPrefs = serde_json::from_slice(&saved).unwrap();
        assert_eq!(loaded, prefs);
        loaded.library.active = None;
        assert_eq!(loaded.pins, [ToolbarKey::Field, ToolbarKey::Layers]);
        assert_eq!(loaded.library.sets[0].tab().items[1], "future.tool");
    }
    #[test]
    fn broken_sets_do_not_discard_the_rest_of_the_toolbar() {
        for json in [
            r#"{"sets":[],"active":2}"#,
            r#"{"sets":[{"name":"One","active":0,"tabs":[]}],"active":0}"#,
            r#"{"sets":[{"name":"Midnight","active":0,"tabs":[{"name":"Home","items":[]}]}],"active":0}"#,
            r#"{"sets":[{"name":"Set","active":0,"tabs":[{"name":"Home","items":["x","x"]}]}],"active":0}"#,
            r#"{"sets":"old-format"}"#,
        ] {
            let raw = format!(r#"{{"pins":["Layers"],"library":{json}}}"#);
            let prefs: ToolbarPrefs = serde_json::from_str(&raw).unwrap();
            assert_eq!(prefs.pins, [ToolbarKey::Layers]);
            assert_eq!(prefs.library, Library::default());
        }
    }
    #[test]
    fn drag_preserves_order_and_rejects_duplicates_and_full_tabs() {
        let mut lib = Library::default();
        lib.create(vec!["a".into(), "b".into(), "c".into()]);
        let set = lib.current_mut().unwrap();
        set.move_pin(0, 2);
        assert_eq!(set.tab().items, ["b", "c", "a"]);
        set.add_tab();
        set.tab_mut().items.push("a".into());
        assert!(!set.transfer(0, 0));
        set.active = 0;
        assert!(set.transfer(1, 1));
        assert_eq!(set.tabs[0].items, ["b", "a"]);
        assert_eq!(set.tab().items, ["a", "c"]);
        set.tabs[0].items = (0..PINS).map(|i| i.to_string()).collect();
        assert!(!set.transfer(1, 0));
        assert_eq!(set.tab().items, ["a", "c"]);
    }
    #[test]
    fn order_and_selection_follow_the_moving_item() {
        let mut lib = Library::default();
        lib.create(vec!["one".into(), "two".into()]);
        let s = lib.current_mut().unwrap();
        assert_eq!(s.move_pin(1, -1), 0);
        assert_eq!(s.move_pin(0, -1), 0);
        assert_eq!(s.move_pin(1, 1), 1);
        assert_eq!(s.tab().items, ["two", "one"]);
        s.add_tab();
        s.tab_mut().items.push("other".into());
        s.move_tab(-1);
        assert_eq!(s.active, 0);
        assert_eq!(s.tab().items, ["other"]);
        assert_eq!(s.tabs[1].items, ["two", "one"]);
        for _ in 0..20 {
            s.add_tab();
        }
        assert_eq!(s.tabs.len(), TABS);
        for _ in 0..20 {
            lib.create(vec![]);
        }
        assert_eq!(lib.sets.len(), SETS);
        assert!(lib.valid());
        lib.current_mut().unwrap().name = "my tools".into();
        assert!(!lib.valid());
    }
}
