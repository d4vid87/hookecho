//! Where a radar volume comes from, per target.
//!
//! Native reads through the on-disk cache; the browser reads through an offline chase pack in
//! IndexedDB (`webcache.rs`) before touching the network, which is what makes a saved loop play
//! with no signal at all. Every timeline fetch goes through here so both caches are one seam, not
//! four call sites each.

use wxdata::level2::{self, Identifier, Scan};

/// One producer per Level II object across live polls, playheads and loop prefetch.
/// The pool releases the producer when its last waiter leaves. Only the existing
/// scan cache owns completed results, so failures and cancelled loads are retryable.
pub(crate) async fn shared_scan(
    loads: &wxdata::shared_read::Pool<Scan>,
    id: Identifier,
    head: bool,
    progress: impl Fn(level2::LoadPhase) + Send + 'static,
) -> anyhow::Result<std::sync::Arc<Scan>> {
    let cache = if head { None } else { crate::paths::cache_dir() };
    // Names include station and provider. Native live polls must bypass disk,
    // while web reads always use the same pack/network path.
    let mut key = id.name().to_owned();
    if !cfg!(target_arch = "wasm32") && cache.is_some() { key.push_str(":disk"); }
    loads.read(key, fetch_with_progress(id, cache, progress)).await
}

/// Fetch and decode one volume, using whatever cache this target has.
///
/// `cache` is the native disk cache directory, or `None` at the live head where the newest object
/// may still be uploading.
pub async fn fetch(id: Identifier, cache: Option<std::path::PathBuf>) -> anyhow::Result<Scan> {
    fetch_with_progress(id, cache, |_| {}).await
}

pub async fn fetch_with_progress(id: Identifier, cache: Option<std::path::PathBuf>, progress: impl Fn(level2::LoadPhase) + Send) -> anyhow::Result<Scan> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = &cache;
        let name = id.name().to_string();
        if let Some(bytes) = crate::webcache::volume(&name).await {
            progress(level2::LoadPhase::Decoding);
            match level2::scan_from_volume_bytes(&name, bytes).await {
                Ok(scan) => {
                    log::debug!("volume {name} came from an offline pack");
                    return Ok(scan);
                }
                Err(error) => {
                    log::warn!("Invalid saved Level II volume {name}; downloading again: {error}");
                    let (bytes, scan) = download_level2_pack_volume(id, progress).await
                        .map_err(|error| anyhow::anyhow!("Saved radar frame {name} is damaged and could not be recovered: {error:#}"))?;
                    if let Err(error) = crate::webcache::replace_packed_volume(&name, &bytes).await {
                        log::warn!("Could not save repaired radar frame {name}: {error}");
                    }
                    return Ok(scan);
                }
            }
        }
    }
    level2::download_scan_with_progress(id, cache, progress).await
}

/// Keep the raw object only after the regular Archive II decoder accepts it.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn download_level2_pack_volume(
    id: Identifier, progress: impl Fn(level2::LoadPhase),
) -> anyhow::Result<(Vec<u8>, Scan)> {
    let name = id.name().to_owned();
    progress(level2::LoadPhase::Downloading);
    let bytes = level2::volume_bytes(id).await?;
    progress(level2::LoadPhase::Decoding);
    let scan = level2::scan_from_volume_bytes(&name, bytes.clone()).await?;
    Ok((bytes, scan))
}

/// The browser's terminal radar packs contain original Level III products, not Archive II bytes.
pub async fn fetch_tdwr_archive(
    http: &reqwest::Client, id: &Identifier, retry: Option<(&Scan, u8)>,
) -> anyhow::Result<(String, chrono::DateTime<chrono::Utc>, Scan, u8)> {
    #[cfg(target_arch = "wasm32")]
    if let Some(scan) = cached_tdwr_archive(id).await {
        let time = id.date_time().ok_or_else(|| anyhow::anyhow!("TDWR frame has no valid time"))?;
        return Ok((id.name().to_owned(), time, scan, 0));
    }
    wxdata::tdwr::fetch_archive_volume(http, id, retry).await
}

pub async fn prefetch_tdwr_archive(http: &reqwest::Client, id: &Identifier) -> anyhow::Result<Scan> {
    #[cfg(target_arch = "wasm32")]
    if let Some(scan) = cached_tdwr_archive(id).await {
        return Ok(scan);
    }
    wxdata::tdwr::fetch_volume_at(http, id).await.map(|(_, _, scan)| scan)
}

#[cfg(target_arch = "wasm32")]
async fn cached_tdwr_archive(id: &Identifier) -> Option<Scan> {
    let bytes = crate::webcache::volume(id.name()).await?;
    match wxdata::tdwr::scan_from_archive_bytes(id, &bytes).await {
        Ok(scan) => Some(scan),
        Err(error) => {
            log::warn!("Invalid saved TDWR volume {}: {error}", id.name());
            None
        }
    }
}
