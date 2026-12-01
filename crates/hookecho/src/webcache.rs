//! Offline chase packs: raw radar volumes kept in IndexedDB so a saved loop plays with no network.
//!
//! The service worker already caches basemap tiles (`web/sw.src.js`, `tiles-v1`) and deliberately
//! excludes radar — a volume is tens of megabytes and the newest one changes every few minutes,
//! which is exactly what a cache-first HTTP cache handles worst. But a chaser about to lose
//! signal wants the opposite trade: pin *these specific* archived volumes, which never change,
//! and read them back with no request at all. That is a pack.
//!
//! Raw Archive II bytes are stored rather than decoded scans, for the same reason the native disk
//! cache stores them: they are smaller, they need no serialization of their own, and they go back
//! through the same decode path either way.
//!
//! ponytail: no eviction inside a pack and no sharing accounting between packs — a volume in two
//! packs is stored once and freed when the last pack referencing it goes. Packs are deleted whole,
//! oldest first, once the store passes [`BYTE_CAP`].

#[cfg(target_arch = "wasm32")]
use anyhow::anyhow;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_futures::JsFuture;
#[cfg(target_arch = "wasm32")]
use web_sys::{IdbDatabase, IdbObjectStore, IdbTransactionMode};

#[cfg(target_arch = "wasm32")]
const DB_NAME: &str = "hookecho-packs";
#[cfg(target_arch = "wasm32")]
const VOLUMES: &str = "volumes";
#[cfg(target_arch = "wasm32")]
const PACKS: &str = "packs";
#[cfg(target_arch = "wasm32")]
const GIS_DB: &str = "hookecho-gis";
#[cfg(target_arch = "wasm32")]
const GIS_SOURCES: &str = "sources";

#[cfg(target_arch = "wasm32")]
pub(crate) type GisWrites = std::collections::BTreeMap<String, (String, String)>;
#[cfg(target_arch = "wasm32")]
pub(crate) type GisSources = std::collections::BTreeMap<String, (String, std::sync::Arc<str>)>;

/// How much radar may sit in IndexedDB before saving a pack evicts the oldest one.
///
/// A browser's quota is a fraction of free disk and is not knowable up front, so this is a
/// self-imposed ceiling well under any plausible quota: about ten loops of a dozen volumes.
#[cfg(target_arch = "wasm32")]
const BYTE_CAP: f64 = 250.0 * 1024.0 * 1024.0;

/// One saved loop.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Pack {
    /// Radar site the loop was saved from.
    pub site: String,
    /// UTC day of the loop, `YYYY-MM-DD`.
    pub date: String,
    /// Volume object names, oldest first — the timeline as it stood when saved.
    pub volumes: Vec<String>,
    /// Immutable native GOES source objects pinned in the shared object cache.
    #[serde(default)]
    pub satellite: Vec<String>,
    /// Immutable MRMS source objects pinned in the shared object cache.
    #[serde(default)]
    pub mrms: Vec<String>,
    /// Imported placefile/GIS source text needed by this pack.
    #[serde(default)]
    pub overlays: std::collections::BTreeMap<String, String>,
    /// Overlay settings paired with [`Self::overlays`].
    #[serde(default)]
    pub placefiles: Vec<crate::settings::PlacefileConfig>,
    /// Unix seconds when it was saved.
    pub saved_at: i64,
    /// Total size of pinned weather bytes, for eviction accounting and the picker's readout.
    pub bytes: f64,
    /// Revalidated against persistent storage when the picker refreshes.
    #[serde(skip)]
    pub available: bool,
}

impl Pack {
    /// Stable key: one pack per site and day, so re-saving a loop replaces it.
    pub fn key(&self) -> String {
        format!("{}-{}", self.site, self.date)
    }

    /// One line for the picker.
    pub fn label(&self) -> String {
        format!(
            "{} {} \u{2014} {} volume{}, {} weather file{}, {:.0} MB",
            self.site,
            self.date,
            self.volumes.len(),
            if self.volumes.len() == 1 { "" } else { "s" },
            self.satellite.len() + self.mrms.len() + self.overlays.len(),
            if self.satellite.len() + self.mrms.len() + self.overlays.len() == 1 {
                ""
            } else {
                "s"
            },
            self.bytes / 1024.0 / 1024.0
        )
    }
}

#[cfg(target_arch = "wasm32")]
static SAVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(target_arch = "wasm32")]
static CANCEL_SAVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(target_arch = "wasm32")]
pub struct SaveGuard;
#[cfg(target_arch = "wasm32")]
impl Drop for SaveGuard {
    fn drop(&mut self) { SAVING.store(false, std::sync::atomic::Ordering::Relaxed); }
}
#[cfg(target_arch = "wasm32")]
pub fn begin_save() -> Option<SaveGuard> {
    if SAVING.swap(true, std::sync::atomic::Ordering::Relaxed) { return None; }
    CANCEL_SAVE.store(false, std::sync::atomic::Ordering::Relaxed);
    set_status(Some("Preparing saved weather…".into()));
    Some(SaveGuard)
}
#[cfg(target_arch = "wasm32")]
pub fn is_saving() -> bool { SAVING.load(std::sync::atomic::Ordering::Relaxed) }
#[cfg(target_arch = "wasm32")]
pub fn cancel_save() { CANCEL_SAVE.store(true, std::sync::atomic::Ordering::Relaxed); }
#[cfg(target_arch = "wasm32")]
pub fn save_cancelled() -> bool {
    let cancelled = CANCEL_SAVE.load(std::sync::atomic::Ordering::Relaxed);
    if cancelled { set_status(Some("Weather download cancelled; no replay saved".into())); }
    cancelled
}

#[cfg(target_arch = "wasm32")]
use wxdata::indexed_db::{await_request, open as open_storage, transaction_done};

#[cfg(target_arch = "wasm32")]
async fn open() -> anyhow::Result<IdbDatabase> {
    open_storage(DB_NAME, &[VOLUMES, PACKS]).await
}

/// The object store for `name`, in a transaction of `mode`.
#[cfg(target_arch = "wasm32")]
fn store(db: &IdbDatabase, name: &str, mode: IdbTransactionMode) -> anyhow::Result<IdbObjectStore> {
    db.transaction_with_str_and_mode(name, mode)
        .and_then(|tx| tx.object_store(name))
        .map_err(|e| anyhow!("{e:?}"))
}

/// Imported sources are user data and never participate in radar cache eviction.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn write_gis_sources(
    sources: std::collections::BTreeMap<String, String>,
) -> anyhow::Result<GisWrites> {
    use sha2::{Digest, Sha256};

    let db = open_storage(GIS_DB, &[GIS_SOURCES]).await?;
    let outcome = async {
        let store = store(&db, GIS_SOURCES, IdbTransactionMode::Readwrite)?;
        let tx = store.transaction();
        let committed = transaction_done(&tx, "Browser storage write aborted (quota or permission)");
        // A replacement must not overwrite a source still referenced by saved preferences.
        let queued = sources.into_iter().map(|(name, content)| {
            let reference = format!("{}{:x}", crate::settings::GIS_STORAGE_PREFIX, Sha256::digest(content.as_bytes()));
            store.put_with_key(&content.as_str().into(), &reference.as_str().into())
                .map_err(|error| anyhow!("{error:?}"))?;
            Ok((name, (reference, content)))
        }).collect::<anyhow::Result<_>>();
        if queued.is_err() { let _ = tx.abort(); }
        let result = JsFuture::from(committed).await.map_err(|error| anyhow!("{error:?}"));
        let writes = queued?;
        result?;
        Ok(writes)
    }.await;
    db.close();
    outcome
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn read_gis_sources<'a>(
    refs: impl Iterator<Item = (&'a String, &'a String)>,
) -> anyhow::Result<GisSources> {
    let mut refs = refs.peekable();
    if refs.peek().is_none() { return Ok(GisSources::new()); }
    let db = open_storage(GIS_DB, &[GIS_SOURCES]).await?;
    let outcome = async {
        let mut sources = GisSources::new();
        for (name, reference) in refs {
            let request = store(&db, GIS_SOURCES, IdbTransactionMode::Readonly)?
                .get(&reference.as_str().into()).map_err(|error| anyhow!("{error:?}"))?;
            if let Some(content) = await_request(request).await?.as_string() {
                sources.insert(name.clone(), (reference.clone(), content.into()));
            }
        }
        Ok(sources)
    }.await;
    db.close();
    outcome
}

/// Raw bytes of one volume, if a pack holds it.
#[cfg(target_arch = "wasm32")]
pub async fn volume(name: &str) -> Option<Vec<u8>> {
    let db = open().await.ok()?;
    let s = store(&db, VOLUMES, IdbTransactionMode::Readonly).ok()?;
    let result = await_request(s.get(&name.into()).ok()?).await;
    db.close();
    let arr = result.ok()?.dyn_into::<js_sys::Uint8Array>().ok()?;
    Some(arr.to_vec())
}

/// Repair an existing object without recreating a volume a concurrent delete removed.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn replace_packed_volume(name: &str, bytes: &[u8]) -> anyhow::Result<()> {
    let db = open().await?;
    let outcome = async {
        let data = store(&db, VOLUMES, IdbTransactionMode::Readwrite)?;
        let tx = data.transaction();
        let committed = transaction_done(&tx, "Radar repair could not be saved");
        let repair = async {
            let key = name.into();
            let request = data.get_key(&key).map_err(|error| anyhow!("{error:?}"))?;
            if !await_request(request).await?.is_undefined() {
                data.put_with_key(&js_sys::Uint8Array::from(bytes), &key)
                    .map_err(|error| anyhow!("{error:?}"))?;
            }
            Ok::<(), anyhow::Error>(())
        }.await;
        if repair.is_err() { let _ = tx.abort(); }
        let result = JsFuture::from(committed).await.map_err(|error| anyhow!("{error:?}"));
        repair?;
        result.map(|_| ())
    }.await;
    db.close();
    outcome
}

/// Every saved pack, newest first.
#[cfg(target_arch = "wasm32")]
pub async fn packs() -> Vec<Pack> {
    checked_packs().await.map(|manifests| manifests.packs).unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
async fn checked_packs() -> anyhow::Result<Manifests> {
    let db = open().await?;
    let mut manifests = list_packs(&db).await?;
    for pack in &mut manifests.packs {
        pack.available = !pack.volumes.is_empty();
        for name in &pack.volumes {
            let found = if let Ok(store) = store(&db, VOLUMES, IdbTransactionMode::Readonly) {
                if let Ok(request) = store.get_key(&name.as_str().into()) {
                    await_request(request).await.is_ok_and(|key| !key.is_undefined())
                } else { false }
            } else { false };
            if !found { pack.available = false; break; }
        }
        for key in &pack.satellite {
            if wxdata::object_cache::get("satellite", key).await.is_none() { pack.available = false; }
        }
        for key in &pack.mrms {
            if wxdata::object_cache::get("mrms", key).await.is_none() { pack.available = false; }
        }
    }
    manifests.packs.sort_by_key(|pack| std::cmp::Reverse(pack.saved_at));
    Ok(manifests)
}

#[cfg(target_arch = "wasm32")]
#[derive(Default)]
struct Manifests {
    packs: Vec<Pack>,
    damaged: Vec<String>,
}

/// Read keys and values together so a damaged record can still be identified by its key.
#[cfg(target_arch = "wasm32")]
async fn list_packs(db: &IdbDatabase) -> anyhow::Result<Manifests> {
    read_manifests(&store(db, PACKS, IdbTransactionMode::Readonly)?).await
}

#[cfg(target_arch = "wasm32")]
async fn read_manifests(store: &IdbObjectStore) -> anyhow::Result<Manifests> {
    let keys = store.get_all_keys().map_err(|error| anyhow!("{error:?}"))?;
    let values = store.get_all().map_err(|error| anyhow!("{error:?}"))?;
    let (keys, values) = futures_util::try_join!(await_request(keys), await_request(values))?;
    let (keys, values) = (js_sys::Array::from(&keys), js_sys::Array::from(&values));
    anyhow::ensure!(keys.length() == values.length(), "Saved weather keys and values differ");
    let mut manifests = Manifests::default();
    for (key, value) in keys.iter().zip(values.iter()) {
        let key = key.as_string();
        let pack = value.as_string()
            .and_then(|json| serde_json::from_str::<Pack>(&json).ok())
            .filter(|pack| key.as_deref().is_some_and(|key| pack.key() == key));
        match pack {
            Some(pack) => manifests.packs.push(pack),
            None => manifests.damaged.push(key.unwrap_or_else(|| "Unknown replay".to_owned())),
        }
    }
    Ok(manifests)
}

#[cfg(any(target_arch = "wasm32", test))]
#[derive(Debug, Default, PartialEq)]
struct Unreferenced {
    volumes: Vec<String>,
    satellite: Vec<String>,
    mrms: Vec<String>,
}

#[cfg(any(target_arch = "wasm32", test))]
fn unreferenced_volumes(names: &[String], surviving: &[Pack]) -> Vec<String> {
    names.iter().filter(|name| !surviving.iter().any(|other| other.volumes.contains(name)))
        .cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect()
}

#[cfg(any(target_arch = "wasm32", test))]
fn unreferenced(pack: &Pack, surviving: &[Pack]) -> Unreferenced {
    let unused = |names: &[String], select: fn(&Pack) -> &[String]| {
        names.iter().filter(|name| !surviving.iter().any(|other| select(other).contains(name)))
            .cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect()
    };
    Unreferenced {
        volumes: unreferenced_volumes(&pack.volumes, surviving),
        satellite: unused(&pack.satellite, |pack| &pack.satellite),
        mrms: unused(&pack.mrms, |pack| &pack.mrms),
    }
}

#[cfg(target_arch = "wasm32")]
async fn release_objects(db: &IdbDatabase, pack: &Pack) {
    let Ok(current) = list_packs(db).await else { return };
    if !current.damaged.is_empty() { return; }
    let unused = unreferenced(pack, &current.packs);
    for (family, keys) in [("satellite", &unused.satellite), ("mrms", &unused.mrms)] {
        for key in keys {
            if let Err(error) = wxdata::object_cache::set_pinned(family, key, false).await {
                log::warn!("Could not release saved weather object: {error}");
            }
        }
    }
}

/// Commit the manifest and its radar files together: an aborted write preserves the old pack.
#[cfg(target_arch = "wasm32")]
async fn commit_pack(
    db: &IdbDatabase, key: &str, pack: Option<&Pack>, volumes: Vec<(String, Vec<u8>)>,
) -> anyhow::Result<Option<Pack>> {
    let stores = js_sys::Array::of2(&VOLUMES.into(), &PACKS.into());
    let tx = db.transaction_with_str_sequence_and_mode(&stores, IdbTransactionMode::Readwrite)
        .map_err(|error| anyhow!("{error:?}"))?;
    let committed = transaction_done(&tx, "Browser storage write aborted (quota or permission)");
    let queued = async {
        let data = tx.object_store(VOLUMES).map_err(|error| anyhow!("{error:?}"))?;
        let manifests = tx.object_store(PACKS).map_err(|error| anyhow!("{error:?}"))?;
        let mut current = read_manifests(&manifests).await?;
        let previous = current.packs.iter().find(|old| old.key() == key).cloned();
        current.packs.retain(|old| old.key() != key);
        if let Some(pack) = pack { current.packs.push(pack.clone()); }
        anyhow::ensure!(pack.is_none() || !save_cancelled(), "Weather download cancelled; no replay saved");
        // Consume queued buffers instead of retaining a second full pack until commit completes.
        for (name, bytes) in volumes {
            data.put_with_key(&js_sys::Uint8Array::from(bytes.as_slice()), &name.as_str().into())
                .map_err(|error| anyhow!("{error:?}"))?;
        }
        // A damaged manifest may still own these volumes. Preserve its data until recovery.
        if current.damaged.is_empty() {
            let request = data.get_all_keys().map_err(|error| anyhow!("{error:?}"))?;
            let names: Vec<_> = js_sys::Array::from(&await_request(request).await?).iter()
                .filter_map(|value| value.as_string()).collect();
            for name in unreferenced_volumes(&names, &current.packs) {
                data.delete(&name.as_str().into()).map_err(|error| anyhow!("{error:?}"))?;
            }
        }
        anyhow::ensure!(pack.is_none() || !save_cancelled(), "Weather download cancelled; no replay saved");
        if let Some(pack) = pack {
            manifests.put_with_key(&serde_json::to_string(pack)?.as_str().into(), &key.into())
                .map_err(|error| anyhow!("{error:?}"))?;
        } else {
            manifests.delete(&key.into()).map_err(|error| anyhow!("{error:?}"))?;
        }
        Ok::<_, anyhow::Error>(previous)
    }.await;
    if queued.is_err() { let _ = tx.abort(); }
    let result = JsFuture::from(committed).await.map_err(|error| anyhow!("{error:?}"));
    let previous = queued?;
    result?;
    Ok(previous)
}

/// Save all requested files or preserve the previous replay. The caller holds SaveGuard.
#[cfg(target_arch = "wasm32")]
pub async fn save_pack(
    site: &str,
    date: &str,
    volumes: Vec<(String, Vec<u8>)>,
    satellite: Vec<String>,
    mrms: Vec<String>,
    overlays: std::collections::BTreeMap<String, String>,
    placefiles: Vec<crate::settings::PlacefileConfig>,
) -> anyhow::Result<Pack> {
    anyhow::ensure!(!volumes.is_empty(), "nothing in the loop to save");
    let mut pack = Pack {
        site: site.into(), date: date.into(),
        volumes: volumes.iter().map(|(name, _)| name.clone()).collect(),
        satellite: satellite.into_iter().collect::<std::collections::BTreeSet<_>>().into_iter().collect(),
        mrms: mrms.into_iter().collect::<std::collections::BTreeSet<_>>().into_iter().collect(),
        bytes: volumes.iter().map(|(_, bytes)| bytes.len() as f64).sum::<f64>()
            + overlays.values().map(|text| text.len() as f64).sum::<f64>(),
        overlays, placefiles, saved_at: chrono::Utc::now().timestamp(), available: true,
    };
    anyhow::ensure!(pack.bytes <= BYTE_CAP, "Weather pack exceeds 250 MiB; save fewer frames or layers");
    let db = open().await?;
    for (family, keys) in [("satellite", &pack.satellite), ("mrms", &pack.mrms)] {
        for key in keys {
            let object = wxdata::object_cache::get(family, key).await
                .ok_or_else(|| anyhow!("{family} file missing; reload the layer before saving"))?;
            pack.bytes += object.bytes.len() as f64;
        }
    }
    anyhow::ensure!(pack.bytes <= BYTE_CAP, "Weather pack exceeds 250 MiB; save fewer frames or layers");
    let result = async {
        for (family, keys) in [("satellite", &pack.satellite), ("mrms", &pack.mrms)] {
            for key in keys {
                anyhow::ensure!(!save_cancelled(), "Weather download cancelled; no replay saved");
                wxdata::object_cache::set_pinned(family, key, true).await?;
            }
        }
        anyhow::ensure!(!save_cancelled(), "Weather download cancelled; no replay saved");
        commit_pack(&db, &pack.key(), Some(&pack), volumes).await
    }.await;
    match result {
        Err(error) => {
            release_objects(&db, &pack).await;
            return Err(error);
        }
        Ok(Some(previous)) => release_objects(&db, &previous).await,
        Ok(None) => {}
    }
    evict(&db, &pack.key()).await;
    Ok(pack)
}

/// Delete oldest packs until the manifests fit under the cap.
#[cfg(target_arch = "wasm32")]
async fn evict(db: &IdbDatabase, keep: &str) {
    let Ok(manifests) = list_packs(db).await else { return };
    if !manifests.damaged.is_empty() { return; }
    let mut all = manifests.packs;
    let mut total: f64 = all.iter().map(|pack| pack.bytes).sum();
    all.sort_by_key(|pack| pack.saved_at);
    for pack in all {
        if total <= BYTE_CAP { break; }
        if pack.key() == keep { continue; }
        if delete_pack(db, &pack).await.is_ok() { total -= pack.bytes; }
    }
}

/// Delete the manifest and unshared radar files atomically, then release unshared weather pins.
#[cfg(target_arch = "wasm32")]
async fn delete_pack(db: &IdbDatabase, pack: &Pack) -> anyhow::Result<()> {
    if let Some(previous) = commit_pack(db, &pack.key(), None, Vec::new()).await? {
        release_objects(db, &previous).await;
    }
    Ok(())
}

/// Serialize delete with save so it cannot remove files a replacement is about to reference.
#[cfg(target_arch = "wasm32")]
pub async fn remove(key: String) {
    let Some(_guard) = begin_save() else { return };
    let result = async {
        let db = open().await?;
        if let Some(pack) = list_packs(&db).await?.packs.into_iter().find(|pack| pack.key() == key) {
            delete_pack(&db, &pack).await?;
        }
        Ok::<_, anyhow::Error>(())
    }.await;
    set_status(Some(match result {
        Ok(()) => "Saved weather deleted".into(),
        Err(error) => format!("Could not delete saved weather: {error}"),
    }));
}

/// What the UI reads: the packs on hand and the last progress line. Filled by the async saves and
/// loads, which have nowhere else to put a result — the picker is drawn from a `&mut self` the
/// spawned task cannot hold.
#[cfg(target_arch = "wasm32")]
#[derive(Default)]
struct PickerState {
    packs: std::sync::Arc<[std::sync::Arc<Pack>]>,
    damaged: Vec<String>,
    status: Option<String>,
    requested: bool,
}

#[cfg(target_arch = "wasm32")]
static STATE: std::sync::LazyLock<std::sync::Mutex<PickerState>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(PickerState::default()));

/// Packs known to the UI. The first call kicks off the read that fills them.
#[cfg(target_arch = "wasm32")]
pub fn known_packs(ctx: &egui::Context) -> std::sync::Arc<[std::sync::Arc<Pack>]> {
    let asked = {
        let Ok(mut s) = STATE.lock() else {
            return Default::default();
        };
        std::mem::replace(&mut s.requested, true)
    };
    if !asked {
        let ctx = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            refresh().await;
            ctx.request_repaint();
        });
    }
    STATE.lock().map(|s| s.packs.clone()).unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn damaged_packs() -> Vec<String> {
    STATE.lock().map(|s| s.damaged.clone()).unwrap_or_default()
}

/// The last progress or error line, for the picker.
#[cfg(target_arch = "wasm32")]
pub fn status() -> Option<String> {
    STATE.lock().ok().and_then(|s| s.status.clone())
}

#[cfg(target_arch = "wasm32")]
fn set_status(msg: Option<String>) {
    if let Ok(mut s) = STATE.lock() {
        s.status = msg;
    }
}

#[cfg(target_arch = "wasm32")]
async fn refresh() {
    let result = checked_packs().await;
    if let Ok(mut s) = STATE.lock() {
        match result {
            Ok(manifests) => {
                s.packs = manifests.packs.into_iter().map(std::sync::Arc::new).collect();
                s.damaged = manifests.damaged;
            }
            Err(error) => s.status = Some(format!("Could not read saved weather: {error}")),
        }
    }
}

/// Fetch every volume in `ids` — from the pack store when it is already there, from the bucket
/// otherwise — and save them as one pack.
#[cfg(target_arch = "wasm32")]
pub async fn save_timeline(
    http: &reqwest::Client,
    site: String,
    date: String,
    ids: Vec<wxdata::level2::Identifier>,
    satellite: Vec<String>,
    mrms: Vec<String>,
    overlays: std::collections::BTreeMap<String, String>,
    placefiles: Vec<crate::settings::PlacefileConfig>,
) {
    let total = ids.len();
    let mut out = Vec::new();
    let mut total_bytes = 0;
    let terminal = wxdata::tdwr::is_tdwr(&site);
    for (i, id) in ids.into_iter().enumerate() {
        if save_cancelled() { return; }
        let name = id.name().to_string();
        set_status(Some(format!("saving {} of {total}\u{2026}", i + 1)));
        let cached = volume(&name).await;
        let bytes = if terminal {
            match cached {
                Some(bytes) if wxdata::tdwr::scan_from_archive_bytes(&id, &bytes).await.is_ok() => Ok(bytes),
                _ => wxdata::tdwr::archive_volume_bytes(http, &id).await,
            }
        } else {
            match cached {
                Some(bytes) if wxdata::level2::scan_from_volume_bytes(&name, bytes.clone()).await.is_ok() => Ok(bytes),
                _ => crate::volume::download_level2_pack_volume(id, |_| {}).await.map(|(bytes, _)| bytes),
            }
        };
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(error) => {
                set_status(Some(format!("Weather pack incomplete: {name} failed: {error}. No replay saved.")));
                return;
            }
        };
        total_bytes += bytes.len();
        out.push((name, bytes));
        if total_bytes as f64 > BYTE_CAP {
            set_status(Some("Weather pack exceeds 250 MiB; save fewer frames".into()));
            return;
        }
    }
    if save_cancelled() { return; }
    match save_pack(&site, &date, out, satellite, mrms, overlays, placefiles).await {
        Ok(p) => set_status(Some(format!("saved {}", p.label()))),
        Err(e) => set_status(Some(format!("could not save the pack: {e}"))),
    }
    refresh().await;
}

/// Delete a pack from the picker.
#[cfg(target_arch = "wasm32")]
pub fn spawn_remove(key: String, ctx: &egui::Context) {
    let ctx = ctx.clone();
    wasm_bindgen_futures::spawn_local(async move {
        remove(key).await;
        refresh().await;
        ctx.request_repaint();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(volumes: &[&str], satellite: &[&str], mrms: &[&str]) -> Pack {
        Pack { site: "KTLX".into(), date: "2026-05-20".into(),
            volumes: volumes.iter().map(|name| (*name).into()).collect(),
            satellite: satellite.iter().map(|name| (*name).into()).collect(),
            mrms: mrms.iter().map(|name| (*name).into()).collect(),
            overlays: Default::default(), placefiles: Vec::new(), saved_at: 1, bytes: 3.0, available: true }
    }

    #[test]
    fn replacement_only_releases_files_without_surviving_references() {
        let previous = pack(&["A", "B", "A"], &["sat-old", "sat-shared"], &["mrms-old"]);
        let replacement = pack(&["B", "C"], &["sat-new", "sat-shared"], &[]);
        assert_eq!(unreferenced(&previous, std::slice::from_ref(&replacement)), Unreferenced {
            volumes: vec!["A".into()], satellite: vec!["sat-old".into()], mrms: vec!["mrms-old".into()],
        });
        let other = pack(&["A"], &["sat-old"], &["mrms-old"]);
        assert_eq!(unreferenced(&previous, &[replacement, other]), Unreferenced::default());
    }

    #[test]
    fn failed_save_rollback_keeps_the_previous_packs_pins() {
        let previous = pack(&["A", "B"], &["sat-shared"], &["mrms-shared"]);
        let failed = pack(&["B", "C"], &["sat-new", "sat-shared"], &["mrms-new", "mrms-shared"]);
        assert_eq!(unreferenced(&failed, &[previous]), Unreferenced {
            volumes: vec!["C".into()], satellite: vec!["sat-new".into()], mrms: vec!["mrms-new".into()],
        });
    }

    #[test]
    fn deleting_last_pack_releases_all_its_files_once() {
        let last = pack(&["A", "A", "B"], &["sat", "sat"], &["mrms"]);
        assert_eq!(unreferenced(&last, &[]), Unreferenced {
            volumes: vec!["A".into(), "B".into()], satellite: vec!["sat".into()], mrms: vec!["mrms".into()],
        });
    }

    #[test]
    fn a_pack_round_trips_through_its_manifest() {
        let p = Pack {
            site: "KTLX".into(),
            date: "2026-05-20".into(),
            volumes: vec!["KTLX20260520_231502_V06".into()],
            satellite: vec!["ABI-L2-CMIPC/example.nc".into()],
            mrms: vec!["MergedReflectivityQCComposite/example.grib2.gz".into()],
            overlays: std::collections::BTreeMap::from([(
                "gis:damage.geojson".into(),
                r#"{"type":"FeatureCollection","features":[]}"#.into(),
            )]),
            placefiles: vec![crate::settings::PlacefileConfig {
                url: "gis:damage.geojson".into(),
                enabled: true,
                opacity: 1.0,
                gis_label_field: None,
                gis_color_field: None,
                gis_valid_start_field: None,
                gis_valid_end_field: None,
            }],
            saved_at: 1_780_000_000,
            bytes: 32.0 * 1024.0 * 1024.0,
            available: false,
        };
        let back: Pack = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back, p);
        assert_eq!(back.key(), "KTLX-2026-05-20");
        assert_eq!(
            back.label(),
            "KTLX 2026-05-20 — 1 volume, 3 weather files, 32 MB"
        );
        let old: Pack = serde_json::from_str(
            r#"{"site":"KTLX","date":"2026-05-20","volumes":[],"saved_at":1,"bytes":0}"#,
        )
        .unwrap();
        assert!(old.satellite.is_empty() && old.mrms.is_empty() && old.overlays.is_empty());
    }
}
