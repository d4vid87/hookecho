//! Native dock documents contain layout data only. The live map is a protected leaf.
//! A tab's identity is its panel or stable command key, independent of its position.
use super::{Host, Tab, Template, Tile};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) enum Item {
    Panel(Tab),
    Control(String),
}
pub(crate) const MAP: Item = Item::Panel(Tab::Map);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Node {
    Group {
        tabs: Vec<Item>,
        active: usize,
    },
    Split {
        horizontal: bool,
        share: f32,
        children: Box<[Node; 2]>,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Dock {
    pub root: Node,
    pub pinned: Vec<Item>,
    pub drawers: Vec<(Item, Edge)>,
    pub floats: Vec<(Item, Host)>,
    pub dock_camera: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<[f32; 2]>,
    #[serde(default)]
    pub slots: std::collections::BTreeMap<String, (Edge, f32)>,
}

#[derive(Clone, Debug)]
pub(crate) enum Destination {
    Beside(Item, Edge),
    With(Item),
    Drawer(Edge),
    Float,
    Close,
}

impl Node {
    fn single(item: Item) -> Self {
        Self::Group {
            tabs: vec![item],
            active: 0,
        }
    }
    // Preserve the alternating axes and sibling weights in the shared catalog.
    fn build(tiles: &[Tile], horizontal: bool) -> Self {
        let t = &tiles[0];
        let first = if t.split.is_empty() {
            Self::Group {
                tabs: t.tabs.iter().copied().map(Item::Panel).collect(),
                active: 0,
            }
        } else {
            Self::build(&t.split, !horizontal)
        };
        if tiles.len() == 1 {
            return first;
        }
        Self::Split {
            horizontal,
            share: t.weight / tiles.iter().map(|t| t.weight).sum::<f32>(),
            children: Box::new([first, Self::build(&tiles[1..], horizontal)]),
        }
    }
    pub fn groups(&self, f: &mut impl FnMut(&[Item], usize)) {
        match self {
            Self::Group { tabs, active } => f(tabs, *active),
            Self::Split { children, .. } => {
                for child in children.iter() {
                    child.groups(f);
                }
            }
        }
    }
    pub fn find(&mut self, key: &Item) -> Option<&mut Self> {
        match self {
            Self::Group { tabs, .. } if tabs.contains(key) => Some(self),
            Self::Group { .. } => None,
            Self::Split { children, .. } => children.iter_mut().find_map(|c| c.find(key)),
        }
    }
    fn check(&self, depth: usize) -> bool {
        depth <= 16
            && match self {
                Self::Group { tabs, active } => {
                    *active < tabs.len() && (!tabs.contains(&MAP) || tabs.len() == 1)
                }
                Self::Split {
                    share, children, ..
                } => *share > 0. && *share < 1. && children.iter().all(|c| c.check(depth + 1)),
            }
    }
    // Remove empty groups and promote the surviving sibling.
    fn remove(&mut self, item: &Item) -> bool {
        match self {
            Self::Group { tabs, active } => {
                if let Some(i) = tabs.iter().position(|t| t == item) {
                    tabs.remove(i);
                    if i < *active || *active == tabs.len() {
                        *active = active.saturating_sub(1);
                    }
                }
                tabs.is_empty()
            }
            Self::Split { children, .. } => {
                for i in 0..2 {
                    if children[i].remove(item) {
                        *self = std::mem::replace(&mut children[1 - i], Self::single(MAP));
                        break;
                    }
                }
                false
            }
        }
    }
    fn beside(&mut self, other: Self, edge: Edge) {
        let horizontal = matches!(edge, Edge::Left | Edge::Right);
        let first = matches!(edge, Edge::Left | Edge::Top);
        let share = if horizontal { 0.26 } else { 0.23 };
        let old = std::mem::replace(self, Self::single(MAP));
        *self = Self::Split {
            horizontal,
            share: if first { share } else { 1. - share },
            children: Box::new(if first { [other, old] } else { [old, other] }),
        };
    }
}
impl Dock {
    pub fn new(t: &Template) -> Self {
        let drawers = vec![];
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        let drawers = if t.id == super::Factory::Workspace {
            vec![
                (Item::Panel(Tab::Layers), Edge::Left),
                (Item::Panel(Tab::Places), Edge::Left),
                (Item::Panel(Tab::Warnings), Edge::Right),
                (Item::Panel(Tab::Scale), Edge::Bottom),
                (Item::Panel(Tab::Forecast), Edge::Bottom),
            ]
        } else {
            drawers
        };
        Self {
            root: Node::build(&t.tiles, true),
            pinned: vec![],
            drawers,
            floats: vec![],
            dock_camera: false,
            camera: None,
            slots: Default::default(),
        }
    }
    pub fn items(&self) -> Vec<Item> {
        let mut items = vec![];
        self.root
            .groups(&mut |tabs, _| items.extend_from_slice(tabs));
        items.extend(self.drawers.iter().map(|(i, _)| i.clone()));
        items.extend(self.floats.iter().map(|(i, _)| i.clone()));
        items
    }
    pub fn valid(&self) -> bool {
        if self.camera.is_some_and(|xy| xy.iter().any(|v| !(0.0..=1.0).contains(v)))
            || self.slots.len() > 8
            || !self.slots.values().all(|(_, s)| (0.1..=0.9).contains(s))
            || !self.root.check(0)
            || self.floats.len() > 16
            || self.drawers.len() > 64
        {
            return false;
        }
        let mut map = false;
        self.root.groups(&mut |tabs, _| map |= tabs.contains(&MAP));
        let mut items = HashSet::new();
        map && self.items().into_iter().all(|item|{
            !matches!(&item,Item::Control(k) if k.is_empty() || k.len()>160 || k.contains(char::is_control))
            && items.insert(item) && items.len()<=96
        }) && self.floats.iter().all(|(_,h)|h.valid())
        && self.drawers.iter().all(|(_,edge)|*edge!=Edge::Top)
        && self.pinned.len()<=items.len() && self.pinned.iter().all(|i|*i!=MAP && items.contains(i))
    }

    pub fn place(&mut self, item: Item, dest: Destination) -> bool {
        if item == MAP || self.pinned.contains(&item) {
            return false;
        }
        let mut next = self.clone();
        next.root.remove(&item);
        next.drawers.retain(|(i, _)| *i != item);
        next.floats.retain(|(i, _)| *i != item);
        match dest {
            Destination::Close => {}
            Destination::Float => next.floats.push((
                item,
                Host {
                    at: [0.5, 0.38],
                    size: [332, 240],
                },
            )),
            Destination::Drawer(edge) => next.drawers.push((item, edge)),
            Destination::Beside(target, edge) => {
                let Some(group) = next.root.find(&target) else {
                    return false;
                };
                group.beside(Node::single(item), edge);
            }
            Destination::With(target) => {
                if target == MAP {
                    return false;
                }
                let Some(Node::Group { tabs, active }) = next.root.find(&target) else {
                    return false;
                };
                *active = tabs.iter().position(|i| *i == target).unwrap() + 1;
                tabs.insert(*active, item);
            }
        }
        if !next.valid() {
            return false;
        }
        *self = next;
        true
    }

    pub fn stack(&mut self, edge: Edge) {
        let mut tabs = self.items();
        tabs.retain(|i| *i != MAP);
        self.root = Node::single(MAP);
        self.floats.clear();
        self.drawers.clear();
        if !tabs.is_empty() {
            self.root.beside(Node::Group { tabs, active: 0 }, edge);
        }
    }
}
