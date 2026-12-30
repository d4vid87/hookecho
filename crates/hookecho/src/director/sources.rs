//! Restricted upstream requests for weather bulletins and basemap tiles.
use super::{plain, reply, Reply};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, Utc};
use hyper::body::Bytes;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, RwLock};

const PLANET: &str = "https://tiles.openfreemap.org/planet";
const ALERTS: &str = "https://api.weather.gov/alerts/active?status=actual&message_type=alert,update&event=Tornado%20Warning,Severe%20Thunderstorm%20Warning,Flash%20Flood%20Warning";
const OUTLOOK: &str = "https://www.spc.noaa.gov/products/outlook/day1otlk_cat.lyr.geojson";

struct Entry {
    url: String,
    expires: Instant,
    bytes: Bytes,
}

pub(super) struct Sources {
    client: reqwest::Client,
    entries: RwLock<VecDeque<Entry>>,
    // Parallel tiles share the same manifest request.
    manifest: Mutex<()>,
}

impl Sources {
    pub(super) fn new() -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent("HookEcho Broadcast (https://hookecho.io)")
            .timeout(Duration::from_secs(13))
            .build()?;
        Ok(Self {
            client,
            entries: Default::default(),
            manifest: Default::default(),
        })
    }

    async fn cached(&self, url: &str, ttl: u64) -> Result<Bytes> {
        if let Some(hit) = self
            .entries
            .read()
            .await
            .iter()
            .find(|e| e.url == url && e.expires > Instant::now())
        {
            return Ok(hit.bytes.clone());
        }
        let request = || self.client.get(url).send();
        let response = match request().await {
            Ok(r) => r,
            Err(_) => request().await?,
        };
        let mut response = response.error_for_status()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                bytes.len() + chunk.len() <= 16 * 1024 * 1024,
                "Data limit exceeded"
            );
            bytes.extend_from_slice(&chunk);
        }
        let bytes = Bytes::from(bytes);
        let now = Instant::now();
        let mut cache = self.entries.write().await;
        cache.retain(|e| e.expires > now && e.url != url);
        let mut size = cache.iter().map(|e| e.bytes.len()).sum::<usize>() + bytes.len();
        while size > 48 * 1024 * 1024 || cache.len() >= 240 {
            let Some(e) = cache.pop_front() else { break };
            size -= e.bytes.len();
        }
        cache.push_back(Entry {
            url: url.to_owned(),
            expires: now + Duration::from_secs(ttl),
            bytes: bytes.clone(),
        });
        Ok(bytes)
    }

    pub(super) async fn get(&self, path: &str, time: &str) -> Result<Reply> {
        if let Some(key) = path.strip_prefix("/tile/") {
            let Some([z, x, y]) = tile(key) else {
                return Ok(plain(400, "Invalid tile"));
            };
            let manifest = {
                let _guard = self.manifest.lock().await;
                self.cached(PLANET, 3600).await?
            };
            let json: serde_json::Value = serde_json::from_slice(&manifest)?;
            let template = json["tiles"][0].as_str().context("Missing map tiles")?;
            ensure!(
                template.starts_with("https://tiles.openfreemap.org/planet/"),
                "Invalid map host"
            );
            let url = template
                .replace("{z}", z)
                .replace("{x}", x)
                .replace("{y}", y);
            return Ok(reply(
                200,
                "application/octet-stream",
                self.cached(&url, 3600).await?,
            ));
        }
        let at = || {
            time.parse::<i64>()
                .ok()
                .filter(|_| time.len() == 13)
                .and_then(DateTime::<Utc>::from_timestamp_millis)
        };
        let (url, ttl) = match path {
            "/warnings" if time == "live" => (ALERTS.to_owned(), 30),
            "/warnings" => {
                let Some(t) = at() else {
                    return Ok(plain(400, "Invalid warning time"));
                };
                (
                    format!(
                        "https://mesonet.agron.iastate.edu/geojson/sbw.py?ts={}",
                        t.format("%Y-%m-%dT%H:%M:%SZ")
                    ),
                    // Rehearsals revisit the same historical sweep. Keep live alerts on the short TTL.
                    3600,
                )
            }
            "/reports" => {
                let Some(t) = at() else {
                    return Ok(plain(400, "Invalid report time"));
                };
                let start = t - chrono::Duration::hours(2);
                (
                    format!(
                        "https://mesonet.agron.iastate.edu/geojson/lsr.php?sts={}&ets={}",
                        start.format("%Y%m%d%H%M"),
                        t.format("%Y%m%d%H%M")
                    ),
                    60,
                )
            }
            "/outlook" => (OUTLOOK.to_owned(), 120),
            _ => return Ok(plain(404, "Unknown request")),
        };
        Ok(reply(
            200,
            "application/json",
            self.cached(&url, ttl).await?,
        ))
    }
}

fn tile(key: &str) -> Option<[&str; 3]> {
    let mut parts = key.split('/');
    let coords = [parts.next()?, parts.next()?, parts.next()?];
    if parts.next().is_some()
        || coords
            .iter()
            .any(|s| s.is_empty() || s.len() > 5 || !s.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let z = coords[0].parse::<u32>().ok()?;
    (z <= 13 && coords[1].parse::<u32>().ok()? < 1 << z && coords[2].parse::<u32>().ok()? < 1 << z)
        .then_some(coords)
}
