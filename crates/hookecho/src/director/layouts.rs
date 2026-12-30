//! Local operator preferences only. No access to feed ownership, weather, or shots.
use super::{json, json_reply, plain, Reply};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::Path,
};

pub(super) const LIMIT: usize = 32 * 1024;
const GROUPS: [&str; 6] = ["tools", "products", "playback", "panels", "extra", "shots"];
const TABS: [&str; 6] = [
    "warnings", "radar", "graphics", "media", "depth", "settings",
];
const TOOLS: [&str; 7] = ["pan", "pen", "arrow", "circle", "path", "probe", "track"];
const PRODUCTS: [&str; 6] = ["REF", "VEL", "CC", "ZDR", "SW", "KDP"];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    version: u8,
    share: u8,
    reverse: bool,
    preview: Vec<String>,
    program: Vec<String>,
    bottom: Vec<String>,
    tabs: Vec<String>,
    other: Vec<String>,
    tools: Vec<String>,
    products: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    sizes: BTreeMap<String, PanelSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    flex: Option<Split>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Split {
    w: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    children: Vec<Split>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tabs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    selected: Option<usize>,
}

impl Split {
    fn valid(&self) -> bool {
        let mut remaining = vec![
            "preview", "program", "tools", "products", "playback", "shots",
        ];
        remaining.extend(TABS);
        self.visit(0, &mut remaining) && remaining.is_empty()
    }

    fn visit(&self, depth: usize, remaining: &mut Vec<&str>) -> bool {
        if depth > 16 || !(self.w > 0. && self.w <= 1e6) {
            return false;
        }
        if !self.children.is_empty() {
            return self.tabs.is_empty()
                && self.selected.is_none()
                && self
                    .children
                    .iter()
                    .all(|node| node.visit(depth + 1, remaining));
        }
        depth > 0
            && self.selected.is_some_and(|i| i < self.tabs.len())
            && self.tabs.iter().all(|tab| {
                if self.tabs.len() != 1 && matches!(tab.as_str(), "preview" | "program") {
                    return false;
                }
                let Some(index) = remaining.iter().position(|id| *id == tab) else {
                    return false;
                };
                remaining.swap_remove(index);
                true
            })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PanelSize {
    width: u8,   // percentage of dock
    height: u16, // CSS pixels, zero follows content
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preset {
    name: String,
    layout: Layout,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Store {
    revision: u32,
    active: Option<usize>,
    presets: Vec<Preset>,
}

fn complete(parts: &[&[String]], keys: &[&str]) -> bool {
    parts.iter().map(|p| p.len()).sum::<usize>() == keys.len()
        && keys
            .iter()
            .all(|&k| parts.iter().any(|p| p.iter().any(|s| s == k)))
}

fn decode(bytes: &[u8]) -> Option<Store> {
    if bytes.len() > LIMIT {
        return None;
    }
    let store: Store = serde_json::from_slice(bytes).ok()?;
    if store.presets.len() > 12 || store.active.is_some_and(|i| i >= store.presets.len()) {
        return None;
    }
    for (i, p) in store.presets.iter().enumerate() {
        let l = &p.layout;
        if p.name.is_empty()
            || p.name.trim() != p.name
            || p.name.len() > 64
            || p.name.chars().any(char::is_control)
            || p.name.eq_ignore_ascii_case("Midnight")
            || store.presets[..i]
                .iter()
                .any(|prev| prev.name.eq_ignore_ascii_case(&p.name))
            || l.version != 1
            || l.flex.as_ref().is_some_and(|tree| !tree.valid())
            || !(35..=75).contains(&l.share)
            || !complete(&[&l.preview, &l.program, &l.bottom], &GROUPS)
            || l.tabs.is_empty()
            || !complete(&[&l.tabs, &l.other], &TABS)
            || !complete(&[&l.tools], &TOOLS)
            || !complete(&[&l.products], &PRODUCTS)
            || l.sizes.iter().any(|(key, size)| {
                !GROUPS.contains(&key.as_str())
                    || !(20..=100).contains(&size.width)
                    || !(size.height == 0 || (48..=1200).contains(&size.height))
            })
        {
            return None;
        }
    }
    Some(store)
}

fn read(path: &Path) -> io::Result<Option<Store>> {
    let mut bytes = Vec::new();
    match fs::File::open(path) {
        Ok(file) => {
            file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    }
    Ok(decode(&bytes))
}

fn access(dir: &Path, mode: &str, update: Option<Store>) -> io::Result<Reply> {
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{mode}.json"));
    let backup = path.with_extension("bak");
    // Serialize compare-and-swap across separately launched local desks.
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path.with_extension("lock"))?;
    lock.try_lock().map_err(io::Error::from)?;
    let current = read(&path)?;
    let recovered = current.is_none() && (path.exists() || backup.exists());
    let store = match current {
        Some(s) => s,
        None if recovered => read(&backup)?.unwrap_or_default(),
        None => Store::default(),
    };
    let result = |s: Store, recovered| json_reply(json!({"store":s,"recovered":recovered}));
    let Some(mut next) = update else {
        return Ok(result(store, recovered));
    };
    if next.revision != store.revision {
        return Ok(plain(409, "Layout changed in another desk"));
    }
    next.revision = store
        .revision
        .checked_add(1)
        .ok_or_else(|| io::Error::other("Revision overflow"))?;
    let bytes = serde_json::to_vec(&next)?;
    if bytes.len() > LIMIT {
        return Ok(plain(413, "Layout store full"));
    }
    if !recovered {
        crate::settings::atomic_write(&backup, &serde_json::to_vec(&store)?)?;
    } else if path.exists() {
        crate::settings::replace_file(&path, &path.with_extension("invalid"))?;
    }
    crate::settings::atomic_write(&path, &bytes)?;
    Ok(result(next, false))
}

pub(super) async fn serve(mode: &str, bytes: Option<super::Bytes>) -> Reply {
    let mode = match mode {
        "presenter" => "presenter",
        "director" => "director",
        _ => return plain(400, "Unknown desk"),
    };
    let next = match bytes {
        None => None,
        Some(b) => match decode(&b) {
            Some(s) => Some(s),
            None => return plain(400, "Invalid layout"),
        },
    };
    let Some(dir) = crate::paths::config_dir() else {
        return plain(503, "No local profile");
    };
    match tokio::task::spawn_blocking(move || access(&dir.join("broadcast-layouts"), mode, next))
        .await
    {
        Ok(Ok(response)) => response,
        _ => plain(503, "Local layouts unavailable"),
    }
}
