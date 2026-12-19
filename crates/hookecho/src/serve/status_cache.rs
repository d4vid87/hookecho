//! Share a single status refresh across the JSON endpoints and metrics.

use super::{ConnectionPermit, JSON_TTL, Server};
use crate::status;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Keep the shared report separate from the snapshot LRU. Only serialize requested views.
#[derive(Default)]
pub(super) struct StatusCache {
    readers: Arc<AtomicUsize>,
    state: Mutex<StatusState>,
}

#[derive(Default)]
struct StatusState {
    report: Option<(Instant, Vec<status::SpotStatus>)>,
    failed: Option<Instant>,
    views: std::collections::HashMap<String, Vec<u8>>,
}

impl StatusCache {
    fn get(
        &self,
        path: &str,
        collect: impl FnOnce() -> anyhow::Result<Vec<status::SpotStatus>>,
    ) -> anyhow::Result<Vec<u8>> {
        // Reserve the other connections for unrelated routes even during a feed outage.
        let _permit = ConnectionPermit::acquire_up_to(&self.readers, 4)
            .ok_or_else(|| anyhow::anyhow!("status refresh busy"))?;
        let mut state = self.state.lock().map_err(|_| anyhow::anyhow!("status cache unavailable"))?;
        if state.failed.is_some_and(|at| at.elapsed() < Duration::from_secs(10)) {
            anyhow::bail!("status feed temporarily unavailable");
        }
        if state.report.as_ref().is_none_or(|(at, _)| at.elapsed() >= JSON_TTL) {
            match collect() {
                Ok(report) => {
                    state.report = Some((Instant::now(), report));
                    state.failed = None;
                    state.views.clear();
                }
                Err(error) => {
                    state.failed = Some(Instant::now());
                    return Err(error);
                }
            }
        }
        if let Some(body) = state.views.get(path) {
            return Ok(body.clone());
        }
        let (_, report) = state.report.as_ref().expect("successful refresh");
        let body = status_json(report, path)?;
        state.views.insert(path.to_owned(), body.clone());
        Ok(body)
    }

    pub(super) fn age(&self) -> Option<f64> {
        let state = self.state.try_lock().ok()?;
        state.report.as_ref().map(|(at, _)| at.elapsed().as_secs_f64())
    }
}

pub(super) fn cached_json(server: &Server, path: &str) -> anyhow::Result<Vec<u8>> {
    server.status_refresh.get(path, || {
        server.rt.block_on(status::collect(&server.http, &server.spots))
    })
}

fn status_json(report: &[status::SpotStatus], path: &str) -> anyhow::Result<Vec<u8>> {
    let body = match path {
        "/alerts.json" => serde_json::to_vec(
            &report
                .iter()
                .map(|s| serde_json::json!({
                    "name": s.name, "marker_id": s.marker_id, "alerts": s.alerts, "alerts_complete": s.alerts_complete,
                }))
                .collect::<Vec<_>>(),
        )?,
        "/obs.json" => serde_json::to_vec(
            &report
                .iter()
                .map(|s| {
                    let mut v = serde_json::to_value(s).unwrap_or_default();
                    if let Some(map) = v.as_object_mut() {
                        map.remove("alerts");
                        map.remove("alerts_complete");
                    }
                    v
                })
                .collect::<Vec<_>>(),
        )?,
        _ => serde_json::to_vec(&report)?,
    };
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn status_refresh_shares_results_and_backs_off_on_failure() {
        let cache = StatusCache::default();
        assert!(cache.get("/status.json", || anyhow::bail!("offline")).is_err());
        assert!(cache.get("/obs.json", || panic!("duplicate retry")).is_err());
        cache.state.lock().unwrap().failed = None;
        assert_eq!(cache.get("/status.json", || Ok(vec![])).unwrap(), b"[]");
        assert_eq!(cache.get("/alerts.json", || panic!("duplicate fetch")).unwrap(), b"[]");
    }

    #[test]
    fn concurrent_status_routes_share_one_refresh_and_release_capacity() {
        let cache = StatusCache::default();
        let (started, wait_started) = std::sync::mpsc::channel();
        let (finish, wait_finish) = std::sync::mpsc::channel();
        let timeout = Duration::from_secs(5);
        std::thread::scope(|scope| {
            let shared = &cache;
            let owner = scope.spawn(move || shared.get("/status.json", || {
                started.send(()).unwrap();
                wait_finish.recv_timeout(timeout).unwrap();
                Ok(Vec::new())
            }));
            wait_started.recv_timeout(timeout).unwrap();
            let readers = ["/alerts.json", "/obs.json", "/status.json"].map(|path| {
                scope.spawn(move || shared.get(path, || panic!("duplicate collection")))
            });
            let deadline = Instant::now() + timeout;
            while cache.readers.load(Ordering::Relaxed) < 4 {
                assert!(Instant::now() < deadline, "readers never entered the cache");
                std::thread::yield_now();
            }
            let excess = cache.get("/status.json", || panic!("over capacity"));
            assert_eq!(excess.unwrap_err().to_string(), "status refresh busy");
            finish.send(()).unwrap();
            assert_eq!(owner.join().unwrap().unwrap(), b"[]");
            for reader in readers {
                assert_eq!(reader.join().unwrap().unwrap(), b"[]");
            }
        });
        assert_eq!(cache.readers.load(Ordering::Relaxed), 0);
        assert_eq!(cache.get("/status.json", || panic!("lost result")).unwrap(), b"[]");
    }
}
