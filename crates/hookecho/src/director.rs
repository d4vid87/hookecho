//! On-demand Broadcast Mode. No listener or radar jobs during normal map or Field use.
mod assets;
mod feed;
mod layouts;
mod radar;
mod sources;

use anyhow::Result;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    body::{Bytes, Incoming},
    server::conn::http1,
    service::service_fn,
    Method, Request, Response,
};
use hyper_util::rt::TokioIo;
use serde_json::{json, Value};
use std::{
    convert::Infallible,
    net::{Ipv4Addr, TcpListener},
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};
use tokio::{
    sync::{Mutex, Semaphore},
    time::timeout,
};

pub const PORT: u16 = 4388;
type Reply = Response<Full<Bytes>>;
fn reply(code: u16, kind: &'static str, bytes: impl Into<Bytes>) -> Reply {
    Response::builder()
        .status(code)
        .header("Content-Type", kind)
        .header("Cache-Control", "no-store")
        .header("X-Frame-Options", "DENY")
        .header("Cross-Origin-Resource-Policy", "same-origin")
        .header("X-Content-Type-Options", "nosniff")
        .header("Referrer-Policy", "no-referrer")
        .body(Full::new(bytes.into()))
        .unwrap()
}
fn plain(code: u16, text: impl Into<Bytes>) -> Reply {
    reply(code, "text/plain; charset=utf-8", text)
}
fn json_reply(value: Value) -> Reply {
    reply(200, "application/json", value.to_string())
}

static SITES: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let mut sites: Vec<Value> =
        serde_json::from_str(include_str!("../../../site/src/data/nexrad-sites.json"))
            .expect("bundled site catalogue");
    sites.retain(|s| s["network"] == "nexrad");
    sites
});

struct Desk {
    host: String,
    radar_origin: Option<String>,
    feed: Mutex<feed::Feed>,
    scans: Mutex<radar::Cache>,
    jobs: Semaphore,
    sources: sources::Sources,
}

impl Desk {
    async fn serve(&self, req: Request<Incoming>) -> Result<Reply> {
        let (head, body) = req.into_parts();
        let header = |key: &str| {
            head.headers
                .get(key)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
        };
        // Radar opens the disarmed home page from a different port. Never
        // extend this exception to embedded views, feeds or control requests.
        // An embedded browser can reopen the popup without user activation.
        // Only the radar server that started this desk may complete that handoff.
        let from_radar = self.radar_origin.as_deref() == Some(header("referer"))
            && matches!(header("sec-fetch-dest"), "empty" | "document");
        let launch = head.method == Method::GET
            && head.uri.path_and_query().is_some_and(|p| p.as_str() == "/")
            && header("sec-fetch-mode") == "navigate"
            && (from_radar || (header("sec-fetch-dest") == "document"
                && header("sec-fetch-user") == "?1"));
        if header("host") != self.host
            || (!launch && matches!(header("sec-fetch-site"), "cross-site" | "same-site"))
        {
            return Ok(plain(403, "Forbidden"));
        }
        let path = head.uri.path();
        let arg = |key: &str| {
            head.uri
                .query()
                .unwrap_or("")
                .split('&')
                .filter_map(|entry| entry.split_once('='))
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v)
                .unwrap_or("")
        };
        if path == "/layouts" {
            // Require a same-origin script even for reads. Never accept the
            // radar launch exception or output credentials for this route.
            if header("x-hookecho-layout") != "1"
                || header("sec-fetch-site") != "same-origin"
                || !header("x-director").is_empty()
            {
                return Ok(plain(403, "Forbidden"));
            }
            let data = match head.method {
                Method::GET => None,
                Method::POST if header("origin") == format!("http://{}", self.host)
                    && header("content-type") == "application/json" => {
                    let Ok(Ok(bytes)) = timeout(
                        Duration::from_secs(3),
                        Limited::new(body, layouts::LIMIT).collect(),
                    ).await else {
                        return Ok(plain(413, "Invalid layout size"));
                    };
                    Some(bytes.to_bytes())
                }
                Method::POST => return Ok(plain(403, "Forbidden")),
                _ => return Ok(plain(405, "Method not allowed")),
            };
            return Ok(layouts::serve(arg("mode"), data).await);
        }
        if head.method == Method::POST {
            let director = header("x-director");
            if director.is_empty()
                || header("origin") != format!("http://{}", self.host)
                || !matches!(path, "/arm" | "/publish" | "/stop" | "/seen")
            {
                return Ok(plain(403, "Forbidden"));
            }
            let data = if path == "/publish" {
                let Ok(Ok(data)) = timeout(
                    Duration::from_secs(3),
                    Limited::new(body, feed::MAX_FRAME).collect(),
                )
                .await
                else {
                    return Ok(plain(400, "Invalid frame"));
                };
                data.to_bytes()
            } else {
                Bytes::new()
            };
            return Ok(self.feed.lock().await.handle(
                path,
                director,
                arg("id"),
                data,
                Instant::now(),
            ));
        }
        if head.method != Method::GET {
            return Ok(plain(405, "Method not allowed"));
        }
        if let Some(asset) = assets::get(path, self.radar_origin.as_deref()) {
            return Ok(asset);
        }
        match path {
            "/frame" => {
                Ok(self
                    .feed
                    .lock()
                    .await
                    .handle(path, "", arg("id"), Bytes::new(), Instant::now()))
            }
            "/sites" => Ok(json_reply(json!(&*SITES))),
            "/scans" => {
                let site = arg("site");
                let Ok(day) = arg("day").parse::<chrono::NaiveDate>() else {
                    return Ok(plain(400, "Invalid date"));
                };
                if !radar::station(site) {
                    return Ok(plain(400, "Invalid station"));
                }
                let ids = wxdata::level2::list_volumes(site, day).await?;
                let scans: Vec<_> = ids
                    .iter()
                    .map(|id| id.name())
                    .filter(|name| name.starts_with(site) && radar::valid_object(name))
                    .collect();
                Ok(json_reply(json!(scans)))
            }
            "/data" => {
                let Ok(query) = radar::Request::parse(|key| arg(key).to_owned()) else {
                    return Ok(plain(400, "Invalid sweep"));
                };
                let Ok(_job) = self.jobs.try_acquire() else {
                    return Ok(plain(503, "Radar busy, retry shortly"));
                };
                let mut cache = self.scans.lock().await;
                let (meta, bytes) = radar::query(query, &mut cache).await?;
                let mut packet = serde_json::to_vec(&json!({"meta":meta,"size":bytes.len()}))?;
                packet.push(b'\n');
                packet.extend_from_slice(&bytes);
                Ok(reply(200, "application/octet-stream", packet))
            }
            _ => self.sources.get(path, arg("time")).await,
        }
    }

    async fn handle(&self, req: Request<Incoming>) -> Result<Reply, Infallible> {
        Ok(
            match timeout(Duration::from_secs(65), self.serve(req)).await {
                Ok(Ok(response)) => response,
                Ok(Err(error)) => {
                    log::warn!("Broadcast source: {error:#}");
                    plain(502, error.to_string().chars().take(180).collect::<String>())
                }
                Err(_) => plain(504, "Source timed out. Refresh to retry."),
            },
        )
    }
}

/// Own the listener for the lifetime of this desktop app, independently of Studio's OBS rundown.
pub struct Director {
    pub port: u16,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Director {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Director {
    pub fn start(rt: &tokio::runtime::Handle, port: u16) -> Result<Self> {
        Self::start_for(rt, port, None)
    }

    fn start_for(rt: &tokio::runtime::Handle, port: u16, radar_origin: Option<&str>) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        let addr = listener.local_addr()?;
        listener.set_nonblocking(true)?;
        let _enter = rt.enter();
        let socket = tokio::net::TcpListener::from_std(listener)?;
        let desk = Arc::new(Desk {
            host: addr.to_string(),
            radar_origin: radar_origin.map(str::to_owned),
            feed: Default::default(),
            scans: Default::default(),
            jobs: Semaphore::new(12),
            sources: sources::Sources::new()?,
        });
        let task = rt.spawn(async move {
            let mut clients = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    Some(_) = clients.join_next(), if !clients.is_empty() => {},
                    accepted = socket.accept(), if clients.len()<64 => {
                        let Ok((stream,_)) = accepted else {
                            tokio::time::sleep(Duration::from_millis(250)).await;
                            continue
                        };
                        let desk = desk.clone();
                        clients.spawn(async move {
                            let service = service_fn(move |req| {
                                let desk = desk.clone();
                                async move { desk.handle(req).await }
                            });
                            let _ = http1::Builder::new().timer(hyper_util::rt::TokioTimer::new())
                                .header_read_timeout(Duration::from_secs(15))
                                .serve_connection(TokioIo::new(stream),service).await;
                        });
                    }
                }
            }
        });
        Ok(Self {
            port: addr.port(),
            task,
        })
    }

    pub(crate) fn ensure(slot: &mut Option<Self>, rt: &tokio::runtime::Handle) -> Result<u16> {
        Self::ensure_for(slot, rt, None)
    }

    pub(crate) fn ensure_for(
        slot: &mut Option<Self>,
        rt: &tokio::runtime::Handle,
        radar_origin: Option<&str>,
    ) -> Result<u16> {
        if let Some(active) = slot.as_ref().filter(|d| !d.task.is_finished()) {
            return Ok(active.port);
        }
        // Never hand a scene to an unrelated process already listening on the preferred port.
        let desk = match Self::start_for(rt, PORT, radar_origin) {
            Err(e)
                if e.downcast_ref::<std::io::Error>()
                    .is_some_and(|io| io.kind() == std::io::ErrorKind::AddrInUse) =>
            {
                Self::start_for(rt, 0, radar_origin)?
            }
            other => other?,
        };
        let port = desk.port;
        *slot = Some(desk);
        Ok(port)
    }
}

pub(crate) fn handoff(site: &str, scan: &str, product: &str, tilt: usize) -> Result<String> {
    anyhow::ensure!(
        SITES.iter().any(|s| s["id"] == site),
        "Select a US NEXRAD station first."
    );
    anyhow::ensure!(
        scan == "live" || (scan.starts_with(site) && radar::valid_object(scan)),
        "Select a complete Level II archive volume first."
    );
    anyhow::ensure!(
        matches!(product, "REF" | "VEL" | "CC" | "ZDR" | "SW" | "KDP") && tilt <= 40,
        "Select a supported Level II product and tilt first."
    );
    Ok(format!(
        "#site={site}&scan={scan}&product={product}&tilt={tilt}"
    ))
}
