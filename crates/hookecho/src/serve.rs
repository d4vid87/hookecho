//! `--serve`: the same answers `--status` prints, over HTTP, plus a radar PNG.
//!
//! For the machine on a shelf with no display attached — Home Assistant polls it, a dashboard
//! embeds the snapshot, `curl` answers "is anything warned at home". It binds loopback unless told
//! otherwise: this speaks for your saved locations, and that is not something to put on a network
//! by accident.
//!
//! Hand-rolled over `std::net::TcpListener`, the same shape as the OAuth loopback in
//! [`crate::cloud`]. A handful of pollers do not justify an async HTTP stack, and the app already
//! carries `reqwest` as a client only.
//!
// ponytail: thread-per-connection blocking server; ceiling is a handful of pollers (Home
// Assistant plus curl). Bring in hyper's server features if concurrency ever matters.

use crate::status::{self, Spot};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a JSON answer is reused before the feeds are asked again.
const JSON_TTL: Duration = Duration::from_secs(60);
/// How long a rendered radar PNG is reused. A volume is ~5 minutes wide, so is this.
const SNAPSHOT_TTL: Duration = Duration::from_secs(300);
/// Edge length of the national mosaic. Wider than a site frame because it carries the whole
/// country, and it is the one image on the landing page.
const NATIONAL_PX: u32 = 1400;
/// Zoom for that frame. The verifier's 4.0 frames CONUS at 1000 px; a wider image at the same
/// zoom just adds ocean, so this buys the extra pixels back as detail.
const NATIONAL_ZOOM: f64 = 4.5;
/// How many built answers are kept. The snapshot key carries `px` and `zoom`, which the client
/// picks, so this cannot be a map that only grows — a poller walking zoom levels would otherwise
/// pin every render it ever asked for.
const ANSWER_CACHE: usize = 64;
/// How many proxied responses are kept, and how many bytes they may take between them. An archive
/// volume is a few MB, so the byte bound is what actually binds; the entry count stops a run of
/// tiny tiles from holding a long tail.
const PROXY_CACHE_ENTRIES: usize = 64;
const PROXY_CACHE_BYTES: usize = 256 * 1024 * 1024;

struct Server {
    spots: Vec<Spot>,
    /// Bearer token every request must carry, or empty for the open behaviour. A user secret:
    /// it lives in settings.json (or the flag) and is never committed.
    token: String,
    /// Whether unauthenticated callers may have the preset frames (`--public`). Off by default:
    /// a server with a token answers nothing without it.
    public: bool,
    /// Directory of static files to serve (the browser build), if this was started with one.
    web_root: Option<std::path::PathBuf>,
    rt: tokio::runtime::Runtime,
    http: reqwest::Client,
    proxy_http: reqwest::Client,
    /// path (plus query, for the snapshot) -> when it was fetched and what it was.
    cache: Mutex<lru::LruCache<String, (Instant, Vec<u8>)>>,
    /// Proxied upstream responses, so one visitor's volume download is the next visitor's cache
    /// hit — which is what the note in `wxdata::net` promised and this server was not doing.
    proxy_cache: Mutex<lru::LruCache<String, ProxyHit>>,
    /// One radar render at a time; a render is seconds long and the JSON routes stay responsive.
    render: Mutex<()>,
    status_refresh: StatusCache,
}

/// Serve until killed. `bind` is an address like `127.0.0.1` or `0.0.0.0`.
pub fn run(
    spots: Vec<Spot>,
    bind: &str,
    port: u16,
    web_root: Option<std::path::PathBuf>,
    token: String,
    public: bool,
) -> anyhow::Result<()> {
    let _ = STARTED.set(Instant::now());
    let listener = TcpListener::bind((bind, port))?;
    let server = Arc::new(Server {
        spots,
        token,
        public,
        web_root,
        // One runtime and one client for the process, not one per request like the headless
        // verifiers build — this one stays up.
        rt: tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?,
        http: reqwest::Client::new(),
        proxy_http: proxy_client(),
        cache: Mutex::new(lru::LruCache::new(
            std::num::NonZeroUsize::new(ANSWER_CACHE).unwrap(),
        )),
        proxy_cache: Mutex::new(lru::LruCache::new(
            std::num::NonZeroUsize::new(PROXY_CACHE_ENTRIES).unwrap(),
        )),
        render: Mutex::new(()),
        status_refresh: StatusCache::default(),
    });
    log::info!("serving on http://{bind}:{port}");
    if bind == "0.0.0.0" {
        if server.token.is_empty() {
            log::warn!("bound to all interfaces — anyone on this network can read your locations");
        } else {
            log::info!("bound to all interfaces, bearer token required");
        }
    }
    let connections = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let Some(permit) = ConnectionPermit::acquire(&connections) else {
                    drop(stream);
                    continue;
                };
                let server = Arc::clone(&server);
                if let Err(error) = std::thread::Builder::new().name("http".into()).spawn(move || {
                    let _permit = permit;
                    if let Err(e) = handle(&server, stream) {
                        log::debug!("connection ended: {e}");
                    }
                }) {
                    log::warn!("could not start HTTP worker: {error}");
                }
            }
            Err(e) => log::warn!("accept failed: {e}"),
        }
    }
    Ok(())
}

const MAX_CONNECTIONS: usize = 32;
const MAX_HEAD_BYTES: usize = 32 * 1024;

struct ConnectionPermit(Arc<AtomicUsize>);

impl ConnectionPermit {
    fn acquire(active: &Arc<AtomicUsize>) -> Option<Self> {
        Self::acquire_up_to(active, MAX_CONNECTIONS)
    }

    fn acquire_up_to(active: &Arc<AtomicUsize>, limit: usize) -> Option<Self> {
        let mut count = active.load(Ordering::Relaxed);
        while count < limit {
            match active.compare_exchange_weak(count, count + 1, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => return Some(Self(Arc::clone(active))),
                Err(current) => count = current,
            }
        }
        None
    }
}

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Bound the entire header read, including clients sending a byte just before each timeout.
fn read_request_head(stream: TcpStream, timeout: Duration) -> anyhow::Result<(String, Vec<String>)> {
    let mut reader = BufReader::new(stream);
    let deadline = Instant::now() + timeout;
    let mut budget = MAX_HEAD_BYTES;
    let mut lines = Vec::new();
    loop {
        anyhow::ensure!(lines.len() <= 65, "too many request headers");
        let mut line = Vec::new();
        loop {
            let remaining = deadline.checked_duration_since(Instant::now())
                .filter(|d| !d.is_zero()).ok_or_else(|| anyhow::anyhow!("request header timeout"))?;
            reader.get_ref().set_read_timeout(Some(remaining))?;
            let buf = reader.fill_buf()?;
            anyhow::ensure!(Instant::now() < deadline, "request header timeout");
            anyhow::ensure!(!buf.is_empty(), "incomplete request headers");
            let n = buf.iter().position(|b| *b == b'\n').map_or(buf.len(), |i| i + 1);
            anyhow::ensure!(n <= budget, "request headers too large");
            line.extend_from_slice(&buf[..n]);
            budget -= n;
            reader.consume(n);
            if line.last() == Some(&b'\n') { break; }
        }
        let line = String::from_utf8(line)?;
        if line.trim().is_empty() {
            anyhow::ensure!(!lines.is_empty(), "missing request line");
            return Ok((lines.remove(0), lines));
        }
        anyhow::ensure!(lines.len() < 65, "too many request headers");
        lines.push(line);
    }
}

#[cfg(test)]
mod request_limit_tests {
    use super::*;

    fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        (client, listener.accept().unwrap().0)
    }

    #[test]
    fn valid_headers_keep_auth_range_and_conditional_values() {
        let (mut client, server) = pair();
        client.write_all(b"GET /status.json HTTP/1.1\r\nAuthorization: Bearer abc\r\nRange: bytes=1-2\r\nIf-None-Match: xyz\r\n\r\n").unwrap();
        let (line, headers) = read_request_head(server, Duration::from_secs(1)).unwrap();
        assert!(line.starts_with("GET /status.json "));
        assert_eq!(headers.len(), 3);
        assert_eq!(headers[0].trim(), "Authorization: Bearer abc");
    }

    #[test]
    fn oversized_and_incomplete_headers_are_refused() {
        for bytes in [
            format!("GET /{} HTTP/1.1\r\n\r\n", "x".repeat(MAX_HEAD_BYTES)),
            format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "x".repeat(MAX_HEAD_BYTES)),
            format!("GET / HTTP/1.1\r\n{}\r\n", "X: a\r\n".repeat(65)),
            "GET / HTTP/1.1\r\nX: unfinished".into(),
        ] {
            let (mut client, server) = pair();
            let writer = std::thread::spawn(move || { let _ = client.write_all(bytes.as_bytes()); });
            assert!(read_request_head(server, Duration::from_secs(1)).is_err());
            writer.join().unwrap();
        }
    }

    #[test]
    fn trickling_input_cannot_extend_the_total_header_deadline() {
        let (mut client, server) = pair();
        let writer = std::thread::spawn(move || {
            for _ in 0..100 {
                if client.write_all(b"x").is_err() { break; }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let started = Instant::now();
        assert!(read_request_head(server, Duration::from_millis(40)).is_err());
        assert!(started.elapsed() < Duration::from_secs(1));
        writer.join().unwrap();
    }

    #[test]
    fn connection_slots_are_bounded_and_released() {
        let active = Arc::new(AtomicUsize::new(0));
        let mut permits: Vec<_> = (0..MAX_CONNECTIONS).map(|_| ConnectionPermit::acquire(&active).unwrap()).collect();
        assert!(ConnectionPermit::acquire(&active).is_none());
        permits.pop();
        assert!(ConnectionPermit::acquire(&active).is_some());
        drop(permits);
        assert_eq!(active.load(Ordering::Relaxed), 0);
    }
}

fn handle(server: &Server, mut stream: TcpStream) -> anyhow::Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(15)))?;
    let (line, headers) = read_request_head(stream.try_clone()?, Duration::from_secs(5))?;
    // "GET /status.json?x=1 HTTP/1.1"
    let target = line.split_whitespace().nth(1).unwrap_or("/");
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };

    // The headers were ignored until there was a token to read out of them, and now a proxied
    // response can be revalidated too. Bounded: a client that never sends the blank line, or sends
    // a header wall, is hung up on rather than humoured.
    let mut authorized = server.token.is_empty();
    let mut if_none_match = None;
    let mut range = None;
    {
        let supplied = query_token(query);
        for h in headers {
            let Some((name, value)) = h.split_once(':') else {
                continue;
            };
            let name = name.trim();
            if name.eq_ignore_ascii_case("authorization") {
                if let Some(bearer) = value.trim().strip_prefix("Bearer ") {
                    authorized |= constant_time_eq(bearer.trim(), &server.token);
                }
            } else if name.eq_ignore_ascii_case("if-none-match") {
                if_none_match = Some(value.trim().to_string());
            } else if name.eq_ignore_ascii_case("range") {
                range = Some(value.trim().to_string());
            }
        }
        // A dashboard that can only put things in a URL (a picture element, a widget) has no
        // header to set, so `?token=` is accepted too — on loopback, and for a token the user
        // chose to hand out.
        if let Some(t) = supplied {
            authorized |= constant_time_eq(&t, &server.token);
        }
    }
    let method = line.split_whitespace().next().unwrap_or_default();
    let reply = if regional_radar_bad_method(method, path) {
        ("405 Method Not Allowed", "application/json", br#"{"error":"GET required"}"#.to_vec()).into()
    } else if authorized {
        route(server, path, query, if_none_match.as_deref(), range.as_deref())
    } else if server.public {
        // The public hostname serves the fixed frames the site embeds and nothing else. Anything
        // else — another size, another product, a status page — needs the token, which is how the
        // owner keeps the full parameter surface without handing it to the internet.
        if is_preset(path, query) {
            route(server, path, query, if_none_match.as_deref(), range.as_deref())
        } else {
            count("denied");
            (
                "403 Forbidden",
                "application/json",
                br#"{"error":"presets only"}"#.to_vec(),
            )
                .into()
        }
    } else {
        count("denied");
        (
            "401 Unauthorized",
            "application/json",
            br#"{"error":"missing or bad bearer token"}"#.to_vec(),
        )
            .into()
    };
    let Reply {
        status,
        ctype,
        body,
        headers,
    } = reply;
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    // `no-cache` stays the default for everything this server builds itself — those answers speak
    // for saved locations and go stale in a minute. A route that knows better says so.
    if !headers.iter().any(|(n, _)| *n == "Cache-Control") {
        head.push_str("Cache-Control: no-cache\r\n");
    }
    // Every name and value here is ours (a TTL, a hex digest) — no upstream text reaches a header,
    // which is the same rule `proxy_content_type` enforces for the content type.
    for (name, value) in &headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(&body)?;
    Ok(())
}

/// A response, before it is written.
///
/// Most routes have only three things to say and stay tuples; `headers` exists because `/proxy/`
/// has a `Cache-Control` and an `ETag` of its own, and defaulting it keeps every other arm as it
/// was.
struct Reply {
    status: &'static str,
    ctype: &'static str,
    body: Vec<u8>,
    headers: Vec<(&'static str, String)>,
}

impl From<(&'static str, &'static str, Vec<u8>)> for Reply {
    fn from((status, ctype, body): (&'static str, &'static str, Vec<u8>)) -> Self {
        Self {
            status,
            ctype,
            body,
            headers: Vec::new(),
        }
    }
}

/// Whether an unauthenticated request on a `--public` server is one of the frames the site
/// embeds.
///
/// The site registry is the allowlist: one default frame per known radar, plus the national
/// mosaic and the health page. There is no preset file to keep in step, and no way to ask for a
/// 2048 px render of an arbitrary product by guessing a URL — every knob but `site` has to be
/// absent, and `site` has to be a radar we know.
fn is_preset(path: &str, query: &str) -> bool {
    // `t=` is the cache-buster the page appends; it changes no pixel and is ignored everywhere.
    let keys: Vec<&str> = query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| p.split_once('=').map_or(p, |(k, _)| k))
        .filter(|k| *k != "t")
        .collect();
    match path {
        "/health.json" | "/national.png" | "/national.mp4" => keys.is_empty(),
        "/snapshot.png" | "/loop.gif" | "/loop.mp4" => {
            // `product` is the one knob the site actually turns, and only between the two
            // moments a viewer reads: what it looks like, and which way it's moving.
            if keys != ["site"] && keys != ["site", "product"] && keys != ["product", "site"] {
                return false;
            }
            if let Some(product) = crate::cloud::param(query, "product") {
                if !matches!(product.as_str(), "REF" | "VEL") {
                    return false;
                }
            }
            let Some(site) = crate::cloud::param(query, "site") else {
                return false;
            };
            if wxdata::sites::site_by_id(&site).is_none() {
                return false;
            }
            // A loop steps the volume archive, which only NEXRAD has.
            if path.starts_with("/loop.") && !wxdata::sites::is_nexrad(&site) {
                return false;
            }
            true
        }
        _ => false,
    }
}

/// A rendered image, with the one header that lets a CDN in front of this server do its job.
///
/// The default is `no-cache` (see `respond`), which is right for the JSON routes and wrong for a
/// render: the same frame is reused for `SNAPSHOT_TTL` here, so saying so out loud costs nothing
/// and keeps repeat views off the box entirely.
fn image_reply(ctype: &'static str, body: Vec<u8>) -> Reply {
    Reply {
        status: "200 OK",
        ctype,
        body,
        headers: vec![(
            "Cache-Control",
            format!("public, max-age={}", SNAPSHOT_TTL.as_secs()),
        )],
    }
}

fn route(server: &Server, path: &str, query: &str, if_none_match: Option<&str>, range: Option<&str>) -> Reply {
    count(match path {
        "/" => "index",
        "/status.json" | "/alerts.json" | "/obs.json" | "/health.json"
        | "/v1/status" | "/v1/alerts" | "/v1/health" | "/v1/products" | "/v1/frame" | "/v1/probe" => "json",
        "/cells.json" | "/v1/cells" => "cells",
        "/snapshot.png" | "/v1/snapshot.png" => "snapshot",
        "/national.png" | "/national.mp4" => "national",
        "/loop.gif" | "/loop.mp4" | "/v1/loop.gif" | "/v1/loop.mp4" => "loop",
        "/metrics" => "metrics",
        _ if path.starts_with("/regional-radar/") => "proxy",
        _ if path.starts_with("/proxy/") => "proxy",
        _ => "other",
    });
    match path {
        "/" if server.web_root.is_some() => static_file(server, "/index.html").into(),
        "/" => (
            "200 OK",
            "text/html; charset=utf-8",
            index(server).into_bytes(),
        )
            .into(),
        "/status.json" | "/alerts.json" | "/obs.json" => match cached_json(server, path) {
            Ok(body) => ("200 OK", "application/json", body).into(),
            Err(e) => error_json(e).into(),
        },
        "/cells.json" => match cells_json(server, query) {
            Ok(body) => ("200 OK", "application/json", body).into(),
            Err(e) => error_json(e).into(),
        },
        "/health.json" => match health_json(server) {
            Ok(body) => ("200 OK", "application/json", body).into(),
            Err(e) => error_json(e).into(),
        },
        "/v1/status" => match cached_json(server, "/status.json") {
            Ok(body) => ("200 OK", "application/json", body).into(),
            Err(e) => error_json(e).into(),
        },
        "/v1/alerts" => match cached_json(server, "/alerts.json") {
            Ok(body) => ("200 OK", "application/json", body).into(),
            Err(e) => error_json(e).into(),
        },
        "/v1/health" => match health_json(server) {
            Ok(body) => ("200 OK", "application/json", body).into(),
            Err(e) => error_json(e).into(),
        },
        "/v1/products" => ("200 OK", "application/json", products_json()).into(),
        "/v1/cells" => match cells_json(server, query) {
            Ok(body) => ("200 OK", "application/json", body).into(),
            Err(e) => error_json(e).into(),
        },
        "/v1/frame" => match frame_json(server, query) {
            Ok(body) => ("200 OK", "application/json", body).into(),
            Err(e) => error_json(e).into(),
        },
        "/v1/probe" => match probe_json(server, query) {
            Ok(body) => ("200 OK", "application/json", body).into(),
            Err(e) => error_json(e).into(),
        },
        "/v1/snapshot.png" => match snapshot(server, query) {
            Ok(png) => image_reply("image/png", png),
            Err(e) => error_json(e).into(),
        },
        "/snapshot.png" => match snapshot(server, query) {
            Ok(png) => image_reply("image/png", png),
            Err(e) => error_json(e).into(),
        },
        "/national.png" => match national(server) {
            Ok(png) => image_reply("image/png", png),
            Err(e) => error_json(e).into(),
        },
        "/national.mp4" => match national_clip(server) {
            Ok(body) => image_reply("video/mp4", body),
            Err(e) => error_json(e).into(),
        },
        "/loop.gif" => match loop_clip(server, query, crate::loopexport::LoopFormat::Gif) {
            Ok(body) => image_reply("image/gif", body),
            Err(e) => error_json(e).into(),
        },
        "/loop.mp4" => match loop_clip(server, query, crate::loopexport::LoopFormat::Mp4) {
            Ok(body) => image_reply("video/mp4", body),
            Err(e) => error_json(e).into(),
        },
        "/v1/loop.gif" => match loop_clip(server, query, crate::loopexport::LoopFormat::Gif) {
            Ok(body) => image_reply("image/gif", body),
            Err(e) => error_json(e).into(),
        },
        "/v1/loop.mp4" => match loop_clip(server, query, crate::loopexport::LoopFormat::Mp4) {
            Ok(body) => image_reply("video/mp4", body),
            Err(e) => error_json(e).into(),
        },
        "/metrics" => (
            "200 OK",
            "text/plain; version=0.0.4; charset=utf-8",
            metrics(server).into_bytes(),
        )
            .into(),
        _ if path.starts_with("/regional-radar/") => regional_radar(server, path, query, if_none_match),
        _ if path.starts_with("/proxy/") => proxy(server, path, query, if_none_match, range),
        _ if server.web_root.is_some() => static_file(server, path).into(),
        _ => not_found().into(),
    }
}

/// The `token=` query parameter, if the request carried one.
fn query_token(query: &str) -> Option<String> {
    crate::cloud::param(query, "token")
}

/// Compare without leaking where the two differ through timing. Length is not a secret here (the
/// user chose it), but the content is.
fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes()
        .zip(b.bytes())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

fn not_found() -> (&'static str, &'static str, Vec<u8>) {
    (
        "404 Not Found",
        "application/json",
        br#"{"error":"no such endpoint"}"#.to_vec(),
    )
}

/// Serve a file from `--web-root`. This is the trust boundary: a request path is attacker-chosen
/// text, so anything containing `..` is refused outright rather than normalized and hoped about.
fn static_file(server: &Server, path: &str) -> (&'static str, &'static str, Vec<u8>) {
    let Some(root) = &server.web_root else {
        return not_found();
    };
    let rel = path.trim_start_matches('/');
    if rel.contains("..") || rel.starts_with('/') || rel.contains('\\') {
        log::warn!("refused traversal attempt: {path}");
        return not_found();
    }
    // A directory has an index.html or it has nothing — `--web-root web` could not serve /lite/
    // at all before this, because reading a directory is an error and that read as a 404.
    let file = match rel.is_empty() || rel.ends_with('/') {
        true => root.join(rel).join("index.html"),
        false => root.join(rel),
    };
    match std::fs::read(&file) {
        Ok(body) => ("200 OK", content_type(&file), body),
        Err(_) => not_found(),
    }
}

/// Extension to content type. `application/wasm` is the load-bearing one — browsers refuse to
/// stream-compile a module served as anything else.
fn content_type(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("mp3") => "audio/mpeg",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("svg") => "image/svg+xml",
        Some("ico") => "image/x-icon",
        _ => "application/octet-stream",
    }
}

fn error_json(e: anyhow::Error) -> (&'static str, &'static str, Vec<u8>) {
    log::warn!("request failed: {e}");
    let body = serde_json::json!({ "error": e.to_string() }).to_string();
    ("503 Service Unavailable", "application/json", body.into())
}

/// Keep the shared report separate from the snapshot LRU. Only serialize requested views.
#[derive(Default)]
struct StatusCache {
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

    fn age(&self) -> Option<f64> {
        let state = self.state.try_lock().ok()?;
        state.report.as_ref().map(|(at, _)| at.elapsed().as_secs_f64())
    }
}

fn cached_json(server: &Server, path: &str) -> anyhow::Result<Vec<u8>> {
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

/// `GET /cells.json?site=KTLX` — every SCIT storm cell the radar's own algorithms are tracking.
///
/// The same four Level 3 products the storm-attributes table reads, in the same fields, plus the
/// position and forecast track a map needs. What `/status.json` cannot answer: it speaks for
/// saved locations, and "what storms exist near this radar" is a different question.
fn cells_json(server: &Server, query: &str) -> anyhow::Result<Vec<u8>> {
    let site = crate::cloud::param(query, "site").unwrap_or_else(|| "KTLX".to_string());
    if !site.chars().all(|c| c.is_ascii_alphanumeric()) {
        anyhow::bail!("bad site");
    }
    let site = site.to_ascii_uppercase();
    let key = format!("/cells.json?{site}");
    if let Some(hit) = server
        .cache
        .lock()
        .unwrap()
        .get(&key)
        .filter(|(when, _)| when.elapsed() < JSON_TTL)
    {
        return Ok(hit.1.clone());
    }
    let cells = server
        .rt
        .block_on(wxdata::level3::fetch_cells(&server.http, &site));
    let body = serde_json::to_vec(&serde_json::json!({
        "site": site,
        "cells": cells.iter().map(cell_json).collect::<Vec<_>>(),
    }))?;
    server
        .cache
        .lock()
        .unwrap()
        .put(key, (Instant::now(), body.clone()));
    Ok(body)
}

/// One cell on the wire. Hand-written rather than derived: the wire format is a promise to
/// whatever is polling this, and it should not move because a struct field was renamed.
fn cell_json(c: &wxdata::level3::Cell) -> serde_json::Value {
    serde_json::json!({
        "id": c.title,
        "lon": c.lon,
        "lat": c.lat,
        "azimuth_deg": c.az_deg,
        "range_nm": c.range_nm,
        "movement_deg": c.mvt_deg,
        "movement_kt": c.mvt_kt,
        "max_dbz": c.max_dbz,
        "top_kft": c.top_kft,
        "vil": c.vil,
        "poh": c.poh,
        "posh": c.posh,
        "hail_in": c.hail_in,
        "tvs": c.tvs,
        "meso": c.meso,
        "track": c.track.iter().map(|t| serde_json::json!({
            "minutes": t.minutes,
            "lon": t.lon,
            "lat": t.lat,
        })).collect::<Vec<_>>(),
    })
}

/// `GET /health.json` — is this instance actually answering with fresh data?
///
/// A container that is up but has not reached a feed in an hour looks exactly like a healthy one
/// from the outside, which is the failure worth catching. Ages are in seconds; `null` means that
/// answer has never been built in this process.
fn health_json(server: &Server) -> anyhow::Result<Vec<u8>> {
    // Ask for a status build if nothing has yet, so a fresh container reports on real feeds
    // rather than on never having tried.
    let feeds_ok = cached_json(server, "/status.json").is_ok();
    let body = serde_json::to_vec(&serde_json::json!({
        "api_version": 1,
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_secs": STARTED.get().map(|t| t.elapsed().as_secs()),
        "spots": server.spots.len(),
        "feeds_ok": feeds_ok,
        "status_age_secs": server.status_refresh.age(),
        "snapshot_cached": server
            .cache
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, _)| k.starts_with("/snapshot.png"))
            .count(),
    }))?;
    Ok(body)
}

fn products_json() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "api_version": 1,
        "radar_sites": wxdata::sites::sites().iter().map(|site| serde_json::json!({
            "id": site.id,
            "city": site.city,
            "state": site.state,
            "lat": site.latitude,
            "lon": site.longitude,
            "elevation_m": site.elevation_meters,
        })).collect::<Vec<_>>(),
        "radar_products": crate::products::PRODUCTS.iter().map(|product| serde_json::json!({
            "id": product.short,
            "name": product.name,
            "units": product.moment.units(),
        })).collect::<Vec<_>>(),
        "mrms_products": wxdata::mrms::DESCRIPTORS.iter().map(|field| serde_json::json!({
            "id": field.id.0,
            "name": field.display_name,
            "units": field.units,
        })).collect::<Vec<_>>(),
    }))
    .expect("static product catalog serializes")
}

fn selected_radar_object(
    server: &Server,
    query: &str,
) -> anyhow::Result<(Frame, wxdata::level2::Identifier)> {
    let frame = Frame::parse(query)?;
    let requested = crate::cloud::param(query, "time")
        .map(|value| {
            chrono::DateTime::parse_from_rfc3339(&value)
                .map(|time| time.with_timezone(&chrono::Utc))
                .map_err(|_| anyhow::anyhow!("time must be RFC3339"))
        })
        .transpose()?;
    let date = match crate::cloud::param(query, "date") {
        Some(value) => chrono::NaiveDate::parse_from_str(&value, "%Y-%m-%d")
            .map_err(|_| anyhow::anyhow!("date must be YYYY-MM-DD"))?,
        None => requested
            .map(|time| time.date_naive())
            .unwrap_or_else(|| chrono::Utc::now().date_naive()),
    };
    let objects = server
        .rt
        .block_on(wxdata::level2::list_volumes(&frame.site, date))?;
    let object = match requested {
        Some(time) => objects
            .into_iter()
            .filter_map(|object| object.date_time().map(|at| (object, (at - time).abs())))
            .min_by_key(|(_, distance)| *distance)
            .map(|(object, _)| object),
        None => objects.into_iter().next_back(),
    }
    .ok_or_else(|| anyhow::anyhow!("no radar volumes for {} on {date}", frame.site))?;
    Ok((frame, object))
}

fn frame_json(server: &Server, query: &str) -> anyhow::Result<Vec<u8>> {
    let (frame, object) = selected_radar_object(server, query)?;
    Ok(serde_json::to_vec(&serde_json::json!({
        "api_version": 1,
        "site": frame.site,
        "product": frame.moment.short_name(),
        "units": frame.moment.units(),
        "tilt_index": frame.tilt,
        "source_object": object.name(),
        "valid_time": object.date_time(),
        "classification": "observed",
    }))?)
}

fn probe_json(server: &Server, query: &str) -> anyhow::Result<Vec<u8>> {
    let lon: f64 = crate::cloud::param(query, "lon")
        .ok_or_else(|| anyhow::anyhow!("lon is required"))?
        .parse()?;
    let lat: f64 = crate::cloud::param(query, "lat")
        .ok_or_else(|| anyhow::anyhow!("lat is required"))?
        .parse()?;
    anyhow::ensure!(
        lon.is_finite()
            && lat.is_finite()
            && (-180.0..=180.0).contains(&lon)
            && (-90.0..=90.0).contains(&lat),
        "invalid probe coordinate"
    );
    let (frame, object) = selected_radar_object(server, query)?;
    let source_object = object.name().to_string();
    let scan = server
        .rt
        .block_on(wxdata::level2::download_scan(object, crate::paths::cache_dir()))?;
    let sample = wxdata::level2::sample_native(
        &scan,
        frame.moment,
        frame.tilt,
        lon,
        lat,
    )
    .ok_or_else(|| anyhow::anyhow!("point is outside the selected radar sweep"))?;
    Ok(serde_json::to_vec(&serde_json::json!({
        "api_version": 1,
        "site": frame.site,
        "product": frame.moment.short_name(),
        "units": frame.moment.units(),
        "tilt_index": frame.tilt,
        "source_object": source_object,
        "valid_time": sample.collected_at,
        "lon": lon,
        "lat": lat,
        "value": sample.value,
        "below_threshold": sample.below_threshold,
        "range_folded": sample.folded,
        "azimuth_deg": sample.azimuth_deg,
        "ground_range_km": sample.ground_range_km,
        "beam_height_ft": sample.beam_height_ft,
        "gate_spacing_km": sample.gate_spacing_km,
        "sampling": "nearest native radial and gate",
    }))?)
}

/// When this process started serving, for `/health.json`.
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// The render knobs every image endpoint shares, parsed out of a query string.
struct Frame {
    site: String,
    moment: wxdata::level2::Moment,
    basemap: crate::tiles::BasemapStyle,
    px: u32,
    zoom: Option<f64>,
    zoom_tag: String,
    tilt: usize,
    /// Built-in alternate palette by name, or `None` for the product's default table.
    palette: Option<String>,
}

impl Frame {
    fn parse(query: &str) -> anyhow::Result<Frame> {
        let site = crate::cloud::param(query, "site").unwrap_or_else(|| "KTLX".to_string());
        let product = crate::cloud::param(query, "product").unwrap_or_else(|| "REF".to_string());
        if !site.chars().all(|c| c.is_ascii_alphanumeric()) {
            anyhow::bail!("bad site");
        }
        let moment = wxdata::level2::Moment::from_code(&product.to_ascii_uppercase())
            .ok_or_else(|| anyhow::anyhow!("unknown product '{product}'"))?;
        // A bare sweep on a blank field is unreadable on a dashboard; the keyless dark vector map
        // is the sane default, and `basemap=none` gets the bare sweep back.
        let basemap = crate::tiles::BasemapStyle::from_slug(
            &crate::cloud::param(query, "basemap").unwrap_or_else(|| "dark".to_string()),
        );
        // A dashboard wants a tile it can fit, and a widget wants its own framing; both are one
        // parameter each on a render that was already happening.
        let size: Option<u32> = crate::cloud::param(query, "size").and_then(|v| v.parse().ok());
        let zoom: Option<f64> = crate::cloud::param(query, "zoom").and_then(|v| v.parse().ok());
        // Elevation index, not degrees: the same number the app's tilt picker uses. A volume has
        // at most a couple of dozen sweeps, and asking past the end is a missing render, not a
        // crash.
        let tilt: usize = crate::cloud::param(query, "tilt")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
            .min(30);
        // Palettes are chosen by exact name from the built-in tables for this product, and
        // an unknown one is a 400 rather than a silent fallback — the caller asked for a specific
        // picture. A name is never a path: this must not become a way to read a file off the
        // server, so nothing here touches the filesystem.
        let palette = match crate::cloud::param(query, "palette") {
            Some(name) => {
                if crate::colormap::named_default(moment) != Some(name.as_str())
                    && !crate::colormap::alt_names(moment).any(|n| n == name)
                {
                    anyhow::bail!("unknown palette '{name}' for {}", moment.short_name());
                }
                Some(name)
            }
            None => None,
        };
        Ok(Frame {
            site,
            moment,
            basemap,
            px: size.unwrap_or(1000).clamp(256, 2048),
            zoom,
            zoom_tag: zoom.map_or_else(|| "auto".to_string(), |z| format!("{z:.2}")),
            tilt,
            palette,
        })
    }

    /// Everything that changes the pixels, in one string — the cache key and the filename both
    /// have to carry all of it. The basemap used to be missing from the filename, so two styles
    /// of the same site raced over one file on disk.
    fn tag(&self) -> String {
        // The palette belongs here for the same reason the basemap does: two callers asking for
        // the same site with different tables would otherwise race over one file on disk.
        let palette = self.palette.as_deref().map_or("std".to_string(), |p| {
            p.chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect()
        });
        format!(
            "{}-{}-{}-{}-{}-{}-{}",
            self.site,
            self.moment.short_name(),
            self.basemap.slug(),
            self.px,
            self.zoom_tag,
            self.tilt,
            palette
        )
    }
}

/// Render one frame to `out` and hand back the PNG bytes. `at` picks an archived volume; `None`
/// is the latest one.
///
/// The renderer builds its own runtime, so it can only be called from a plain thread — which this
/// is, one connection per thread.
fn render_png(
    server: &Server,
    f: &Frame,
    at: Option<chrono::DateTime<chrono::Utc>>,
    out: &std::path::Path,
) -> anyhow::Result<Vec<u8>> {
    // `HH:MM`, with the colon: the archive picker parses on it, and a bare `1230` silently falls
    // through to "the latest volume" — which is a loop of the same frame six times.
    let hhmm = at.map(|t| t.format("%H:%M").to_string());
    {
        let Some(_one_at_a_time) = try_render(server, out)? else {
            return Ok(std::fs::read(out)?);
        };
        // Global knobs on the renderer, set under the same lock that serializes the render.
        crate::headless::set_output(Some((f.px, f.px)), f.zoom);
        // Anything this server hands out is a picture someone will look at away from the app, so
        // it carries its warnings, its caption and its scale. The CLI verifiers do not.
        crate::headless::set_extras(true);
        // Set on every render, `Some` or `None`: an unset palette has to clear whatever the
        // previous caller left behind, exactly like the zoom override.
        crate::headless::set_palette(f.palette.clone());
        crate::headless::run(
            out.to_string_lossy().as_ref(),
            &f.site,
            f.moment,
            f.tilt,
            true,
            None,
            None,
            at.map(|t| t.date_naive()),
            hhmm.as_deref(),
            f.basemap,
            false,
        )?;
    }
    Ok(std::fs::read(out)?)
}

/// The render lock, or `None` when somebody else has it and this frame already exists on disk.
///
/// A crawler walking the site directory asks for a few hundred renders at once. Queued on one
/// mutex the last of them waits an hour — long past the point where the CDN in front gives up, so
/// one crawl turns into an error page for everybody. A request that finds the renderer busy
/// therefore does not wait: it serves whatever is on disk, however old, and is fast about it. A
/// frame that has never been rendered at all is the only case left that can fail.
fn try_render<'a>(
    server: &'a Server,
    out: &std::path::Path,
) -> anyhow::Result<Option<std::sync::MutexGuard<'a, ()>>> {
    match server.render.try_lock() {
        Ok(guard) => Ok(Some(guard)),
        Err(_) if out.is_file() => {
            log::debug!("renderer busy; serving stale {}", out.display());
            Ok(None)
        }
        Err(_) => anyhow::bail!("renderer busy, and this frame has never been rendered"),
    }
}

/// Where rendered frames are kept between requests.
fn snapshot_dir() -> anyhow::Result<std::path::PathBuf> {
    let dir = crate::paths::cache_dir()
        .ok_or_else(|| anyhow::anyhow!("no cache directory"))?
        .join("snapshots");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// The bytes of a rendered file that is younger than `SNAPSHOT_TTL`, if there is one.
///
/// Anything unreadable, empty, or without a usable modified time is treated as absent — a missing
/// cache entry is a re-render, never an error.
fn fresh_on_disk(path: &std::path::Path) -> Option<Vec<u8>> {
    let age = std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .elapsed()
        .ok()?;
    if age >= SNAPSHOT_TTL {
        return None;
    }
    std::fs::read(path).ok().filter(|b| !b.is_empty())
}

/// A radar PNG through the same off-screen renderer the `--headless` verifier uses.
///
// ponytail: one render at a time. `palette=` selects a built-in alternate by name; a caller's
// own `.pal` file is not accepted, because a name can never become a path.
fn snapshot(server: &Server, query: &str) -> anyhow::Result<Vec<u8>> {
    let f = Frame::parse(query)?;
    let key = format!("/snapshot.png?{}", f.tag());
    if let Some(hit) = server
        .cache
        .lock()
        .unwrap()
        .get(&key)
        .filter(|(when, _)| when.elapsed() < SNAPSHOT_TTL)
    {
        return Ok(hit.1.clone());
    }
    let dir = snapshot_dir()?;
    prune_snapshots_hourly(&dir);
    let out = dir.join(format!("snapshot-{}.png", f.tag()));
    // Disk is the cache that survives a restart, and the loop path already reuses frames off it.
    // Without this a process that has just started — or one whose LRU dropped this key — re-renders
    // a file written seconds ago, which is the expensive half of the request.
    let png = match fresh_on_disk(&out) {
        Some(bytes) => bytes,
        None => render_png(server, &f, None, &out)?,
    };
    server
        .cache
        .lock()
        .unwrap()
        .put(key, (Instant::now(), png.clone()));
    Ok(png)
}

/// The MRMS national mosaic, rendered here rather than hotlinked from the NWS.
///
/// One frame for everybody — there is nothing to vary — so the key, the file and the TTL are all
/// fixed. MRMS publishes every couple of minutes and this holds a render for five, which is still
/// fresher than the ten-minute GIF it replaces.
fn national(server: &Server) -> anyhow::Result<Vec<u8>> {
    let key = "/national.png".to_string();
    if let Some(hit) = server
        .cache
        .lock()
        .unwrap()
        .get(&key)
        .filter(|(when, _)| when.elapsed() < SNAPSHOT_TTL)
    {
        return Ok(hit.1.clone());
    }
    let out = snapshot_dir()?.join("national.png");
    let png = match fresh_on_disk(&out) {
        Some(bytes) => bytes,
        None => match try_render(server, &out)? {
            Some(_one_at_a_time) => {
                crate::headless::set_output(
                    Some((NATIONAL_PX, NATIONAL_PX)),
                    Some(NATIONAL_ZOOM),
                );
                crate::headless::set_extras(true);
                crate::headless::set_palette(None);
                crate::headless::run_mrms(out.to_string_lossy().as_ref())?;
                archive_national_frame(&out);
                std::fs::read(&out)?
            }
            None => std::fs::read(&out)?,
        },
    };
    server
        .cache
        .lock()
        .unwrap()
        .put(key, (Instant::now(), png.clone()));
    Ok(png)
}

/// How many national renders the ring keeps. The warm timer runs every four minutes, so fifteen
/// is about an hour of weather — long enough to see a line move, short enough to encode quickly.
const NATIONAL_FRAMES: usize = 15;

fn national_frame_dir() -> anyhow::Result<std::path::PathBuf> {
    let dir = snapshot_dir()?.join("national-frames");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// The sorted ring, oldest first. Names carry the UTC minute, so sorting them is sorting by time.
fn national_frames() -> anyhow::Result<Vec<std::path::PathBuf>> {
    let mut frames: Vec<_> = std::fs::read_dir(national_frame_dir()?)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "png"))
        .collect();
    frames.sort();
    Ok(frames)
}

/// Keep a copy of a freshly rendered mosaic, and drop the oldest once the ring is full.
///
/// Best effort on purpose: the mosaic itself is already on disk and answered, and a full disk or
/// a racing render must not turn `/national.png` into an error page.
fn archive_national_frame(rendered: &std::path::Path) {
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M");
    let copy = || -> anyhow::Result<()> {
        let dir = national_frame_dir()?;
        std::fs::copy(rendered, dir.join(format!("national-{stamp}.png")))?;
        let frames = national_frames()?;
        for old in frames.iter().rev().skip(NATIONAL_FRAMES) {
            let _ = std::fs::remove_file(old);
        }
        Ok(())
    };
    if let Err(e) = copy() {
        log::warn!("national frame not archived: {e}");
    }
}

/// The national mosaic as an hour of motion — the same renders `/national.png` already made,
/// muxed rather than re-rendered, so the loop costs a video encode and nothing else.
fn national_clip(server: &Server) -> anyhow::Result<Vec<u8>> {
    let key = "/national.mp4".to_string();
    if let Some(hit) = server
        .cache
        .lock()
        .unwrap()
        .get(&key)
        .filter(|(when, _)| when.elapsed() < SNAPSHOT_TTL)
    {
        return Ok(hit.1.clone());
    }
    let frames = national_frames()?;
    if frames.len() < 2 {
        anyhow::bail!("not enough national frames yet");
    }
    let out = snapshot_dir()?.join("national.mp4");
    // Re-encode only when the ring has moved on since the last one.
    let newest = frames
        .last()
        .and_then(|p| p.metadata().ok()?.modified().ok());
    let encoded = out.metadata().ok().and_then(|m| m.modified().ok());
    if !matches!((encoded, newest), (Some(e), Some(n)) if e >= n) {
        let images: Vec<_> = frames
            .iter()
            .filter_map(|p| {
                Some(
                    image::load_from_memory(&std::fs::read(p).ok()?)
                        .ok()?
                        .to_rgba8(),
                )
            })
            .collect();
        crate::loopexport::encode_mp4(&images, 6, &out)?;
    }
    let body = std::fs::read(&out)?;
    server
        .cache
        .lock()
        .unwrap()
        .put(key, (Instant::now(), body.clone()));
    Ok(body)
}

/// Rendered loop frames older than this are never wanted again — the window only slides forward.
const LOOP_FRAME_TTL: Duration = Duration::from_secs(2 * 3600);

/// A radar loop as a GIF (or MP4), for the dashboard that wants motion rather than a still.
///
/// This is the Home Assistant camera endpoint: point a `generic` camera or a picture card at it
/// and the last half hour animates. Each frame is a full render, so the answer is cached for the
/// same window a snapshot is, and frames already on disk are reused — a poll a minute later
/// renders one new frame, not six.
///
fn loop_clip(
    server: &Server,
    query: &str,
    format: crate::loopexport::LoopFormat,
) -> anyhow::Result<Vec<u8>> {
    let f = Frame::parse(query)?;
    // Six frames is half an hour of storm, and the ceiling is there because each one is a full
    // render on a machine that is probably also serving snapshots.
    let count: usize = crate::cloud::param(query, "frames")
        .and_then(|v| v.parse().ok())
        .unwrap_or(6)
        .clamp(2, 12);
    let fps: u32 = crate::cloud::param(query, "fps")
        .and_then(|v| v.parse().ok())
        .unwrap_or(2)
        .clamp(1, 10);
    let source_timing = match crate::cloud::param(query, "timing").as_deref() {
        None | Some("fixed") => false,
        Some("source") => true,
        Some(other) => anyhow::bail!("unknown timing '{other}' (use fixed or source)"),
    };
    let ext = match format {
        crate::loopexport::LoopFormat::Gif => "gif",
        crate::loopexport::LoopFormat::Mp4 => "mp4",
    };

    let end = crate::cloud::param(query, "time")
        .map(|value| {
            chrono::DateTime::parse_from_rfc3339(&value)
                .map(|time| time.with_timezone(&chrono::Utc))
                .map_err(|_| anyhow::anyhow!("time must be RFC3339"))
        })
        .transpose()?
        .unwrap_or_else(chrono::Utc::now);
    let date = crate::cloud::param(query, "date")
        .map(|value| {
            chrono::NaiveDate::parse_from_str(&value, "%Y-%m-%d")
                .map_err(|_| anyhow::anyhow!("date must be YYYY-MM-DD"))
        })
        .transpose()?
        .unwrap_or_else(|| end.date_naive());
    let objects = server
        .rt
        .block_on(wxdata::level2::list_volumes(&f.site, date))?;
    let times = select_loop_times(&objects, end, count);
    anyhow::ensure!(times.len() >= 2, "not enough radar frames for a loop");
    let newest = times.last().expect("at least two frames").timestamp();
    let timing_tag = if source_timing { "source" } else { "fixed" };
    let key = format!(
        "/loop.{ext}?{}-{count}-{fps}-{newest}-{timing_tag}",
        f.tag()
    );
    if let Some(hit) = server
        .cache
        .lock()
        .unwrap()
        .get(&key)
        .filter(|(when, _)| when.elapsed() < SNAPSHOT_TTL)
    {
        return Ok(hit.1.clone());
    }

    let dir = snapshot_dir()?;
    let mut frames = Vec::with_capacity(count);
    let mut frame_delays: Vec<u32> = Vec::with_capacity(count);
    let mut last: Option<Vec<u8>> = None;
    let delays_ms = loop_delays(&times, fps, source_timing);
    for (index, at) in times.into_iter().enumerate() {
        let out = dir.join(format!("loop-{}-{}.png", f.tag(), at.format("%Y%m%d-%H%M")));
        // An archived frame never changes, so one already on disk is the answer. Only the newest
        // step is rendered on a repeat poll.
        let png = match std::fs::read(&out) {
            Ok(bytes) if !bytes.is_empty() => bytes,
            _ => render_png(server, &f, Some(at), &out)?,
        };
        // Two steps can land on the same volume — a site scanning every 3.5 minutes has no frame
        // newer than the one three minutes old, so the head of the window repeats it. Identical
        // consecutive frames are a stutter in the loop, not information.
        if last.as_deref() == Some(png.as_slice()) {
            if let Some(delay) = frame_delays.last_mut() {
                *delay = (*delay + delays_ms[index]).min(15 * 60 * 1_000);
            }
            continue;
        }
        frames.push(image::load_from_memory(&png)?.to_rgba8());
        frame_delays.push(delays_ms[index]);
        last = Some(png);
    }
    prune_loop_frames(&dir);
    prune_stale(&dir, "snapshot-", SNAPSHOT_FILE_TTL);

    let clip = dir.join(format!("loop-{}.{ext}", f.tag()));
    match format {
        crate::loopexport::LoopFormat::Gif => {
            crate::loopexport::encode_gif_timed(&frames, &frame_delays, &clip)?
        }
        crate::loopexport::LoopFormat::Mp4 => {
            crate::loopexport::encode_mp4_timed(&frames, &frame_delays, &clip)?
        }
    }
    let body = std::fs::read(&clip)?;
    server
        .cache
        .lock()
        .unwrap()
        .put(key, (Instant::now(), body.clone()));
    Ok(body)
}

fn loop_delays(times: &[chrono::DateTime<chrono::Utc>], fps: u32, source: bool) -> Vec<u32> {
    let mut delays = vec![1_000 / fps.max(1); times.len()];
    if source {
        for (index, pair) in times.windows(2).enumerate() {
            delays[index] = (pair[1] - pair[0])
                .num_milliseconds()
                .clamp(100, 15 * 60 * 1_000) as u32;
        }
        if times.len() > 1 {
            delays[times.len() - 1] = delays[times.len() - 2];
        }
    }
    delays
}

fn select_loop_times(
    objects: &[wxdata::level2::Identifier],
    end: chrono::DateTime<chrono::Utc>,
    count: usize,
) -> Vec<chrono::DateTime<chrono::Utc>> {
    let mut times: Vec<_> = objects
        .iter()
        .filter_map(|object| object.date_time())
        .filter(|time| *time <= end)
        .rev()
        .take(count)
        .collect();
    times.reverse();
    times
}

/// How long a rendered snapshot stays on disk. Longer than a loop frame's TTL because a snapshot
/// URL is shareable and may be fetched again; short enough that a headless box does not keep every
/// render it has ever served (186 MB observed).
const SNAPSHOT_FILE_TTL: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

/// Drop loop frames that have slid out of every window. Without this the cache directory grows by
/// a render every five minutes for as long as the box is up.
fn prune_loop_frames(dir: &std::path::Path) {
    prune_stale(dir, "loop-", LOOP_FRAME_TTL);
}

/// Sweep stale snapshot renders, at most once an hour. Reading the directory on every request
/// would be the wrong shape for a route this hot.
fn prune_snapshots_hourly(dir: &std::path::Path) {
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let Ok(mut last) = LAST.lock() else { return };
    if last.is_some_and(|t| t.elapsed() < Duration::from_secs(3600)) {
        return;
    }
    *last = Some(Instant::now());
    prune_stale(dir, "snapshot-", SNAPSHOT_FILE_TTL);
}

/// Remove files in `dir` named `prefix*` last modified more than `ttl` ago.
///
/// Snapshots needed this too: only the GUI ever swept that directory, so a `--serve` box with no
/// window grew without bound.
fn prune_stale(dir: &std::path::Path, prefix: &str, ttl: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        if !e.file_name().to_string_lossy().starts_with(prefix) {
            continue;
        }
        let stale = e
            .metadata()
            .and_then(|m| m.modified())
            .map(|t| t.elapsed().unwrap_or_default() > ttl)
            .unwrap_or(false);
        if stale {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The route labels `/metrics` reports, in counter order.
const ROUTES: [&str; 9] = [
    "index", "json", "cells", "snapshot", "loop", "metrics", "proxy", "denied", "other",
];
/// One counter per label in [`ROUTES`], bumped on every request in [`route`].
///
// ponytail: flat process-lifetime counters, no histograms or per-status buckets; the ceiling is
// "how busy is this box", and a real client-latency question wants the prometheus crate anyway.
static REQUESTS: [AtomicU64; ROUTES.len()] = [const { AtomicU64::new(0) }; ROUTES.len()];

fn count(label: &str) {
    if let Some(i) = ROUTES.iter().position(|r| *r == label) {
        REQUESTS[i].fetch_add(1, Ordering::Relaxed);
    }
}

/// A Prometheus label value, escaped. **Trust boundary**: spot names are whatever the user typed
/// into the marker dialog, and a stray quote or newline there would otherwise forge label pairs —
/// or whole metric lines — in the scrape. Backslash first, so it does not double-escape the
/// escapes added after it.
fn escape_label(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// The text exposition format, hand-rolled.
///
/// Counters come from [`REQUESTS`]; the gauges are derived on scrape from the same status report
/// `/status.json` serves, so a scrape costs at most one round of feed requests per [`JSON_TTL`]
/// and usually costs nothing.
///
// ponytail: the report is read back out of the JSON cache as `serde_json::Value` rather than
// caching the typed `Vec<SpotStatus>` alongside it — one parse of a few KB per scrape. Cache the
// struct if the gauge set ever grows past a handful of fields.
fn metrics(server: &Server) -> String {
    let mut out = String::new();
    out.push_str("# HELP hookecho_http_requests_total Requests served, by route.\n");
    out.push_str("# TYPE hookecho_http_requests_total counter\n");
    for (label, n) in ROUTES.iter().zip(&REQUESTS) {
        let n = n.load(Ordering::Relaxed);
        let label = escape_label(label);
        out.push_str(&format!(
            "hookecho_http_requests_total{{route=\"{label}\"}} {n}\n"
        ));
    }

    out.push_str("# HELP hookecho_stats_total Perf counters (wxdata::stats).\n");
    out.push_str("# TYPE hookecho_stats_total counter\n");
    for (label, n) in wxdata::stats::snapshot() {
        let label = escape_label(label);
        out.push_str(&format!(
            "hookecho_stats_total{{counter=\"{label}\"}} {n}\n"
        ));
    }

    // What the proxy cache is actually saving: a hit is an upstream fetch that did not happen.
    let (hits, misses) = (
        PROXY_HITS.load(Ordering::Relaxed),
        PROXY_MISSES.load(Ordering::Relaxed),
    );
    let (entries, bytes) = {
        let cache = server.proxy_cache.lock().unwrap();
        (
            cache.len(),
            cache.iter().map(|(_, h)| h.body.len()).sum::<usize>(),
        )
    };
    out.push_str("# HELP hookecho_proxy_cache_hits_total Proxied responses served without an upstream fetch.\n");
    out.push_str("# TYPE hookecho_proxy_cache_hits_total counter\n");
    out.push_str(&format!("hookecho_proxy_cache_hits_total {hits}\n"));
    out.push_str("# HELP hookecho_proxy_cache_misses_total Proxied responses that needed an upstream fetch.\n");
    out.push_str("# TYPE hookecho_proxy_cache_misses_total counter\n");
    out.push_str(&format!("hookecho_proxy_cache_misses_total {misses}\n"));
    out.push_str("# HELP hookecho_proxy_cache_bytes Bytes the proxy cache is holding.\n");
    out.push_str("# TYPE hookecho_proxy_cache_bytes gauge\n");
    out.push_str(&format!("hookecho_proxy_cache_bytes {bytes}\n"));
    out.push_str("# HELP hookecho_proxy_cache_entries Responses the proxy cache is holding.\n");
    out.push_str("# TYPE hookecho_proxy_cache_entries gauge\n");
    out.push_str(&format!("hookecho_proxy_cache_entries {entries}\n"));

    let Ok(body) = cached_json(server, "/status.json") else {
        // A feed being down is not a reason to fail the scrape — the counters above still answer.
        return out;
    };
    let age = server.status_refresh.age().unwrap_or(0.0);
    let Ok(report) = serde_json::from_slice::<Vec<serde_json::Value>>(&body) else {
        return out;
    };

    out.push_str("# HELP hookecho_spot_temp_c Current temperature at a saved location.\n");
    out.push_str("# TYPE hookecho_spot_temp_c gauge\n");
    for spot in &report {
        let (Some(name), Some(f)) = (
            spot.get("name").and_then(|v| v.as_str()),
            spot.get("temp_f").and_then(|v| v.as_f64()),
        ) else {
            continue;
        };
        let c = (f - 32.0) * 5.0 / 9.0;
        out.push_str(&format!(
            "hookecho_spot_temp_c{{spot=\"{}\"}} {c:.2}\n",
            escape_label(name)
        ));
    }

    out.push_str("# HELP hookecho_spot_alerts Active NWS alerts within a location's radius.\n");
    out.push_str("# TYPE hookecho_spot_alerts gauge\n");
    for spot in &report {
        let (Some(name), Some(alerts)) = (
            spot.get("name").and_then(|v| v.as_str()),
            spot.get("alerts").and_then(|v| v.as_array()),
        ) else {
            continue;
        };
        out.push_str(&format!(
            "hookecho_spot_alerts{{spot=\"{}\"}} {}\n",
            escape_label(name),
            alerts.len()
        ));
    }

    out.push_str("# HELP hookecho_data_age_seconds How stale the reported conditions are.\n");
    out.push_str("# TYPE hookecho_data_age_seconds gauge\n");
    out.push_str(&format!("hookecho_data_age_seconds {age:.1}\n"));
    out
}

/// Hosts the CORS proxy will fetch from, exact match only.
///
/// The browser build cannot read most of these directly — NOAA's buckets and the NWS API send no
/// `Access-Control-Allow-Origin` — so the page asks its own origin instead. Compiled in rather
/// than configured: this is the whole security model, and a runtime knob would be one typo away
/// from an open relay.
///
// ponytail: hand-maintained list, so a new feed host means a new entry here; a
// `--proxy-host` flag is the upgrade path if third-party placefiles ever need proxying.
const ALLOWED_HOSTS: &[&str] = &[
    // NEXRAD / TDWR archives and the live chunk stream.
    "unidata-nexrad-level2.s3.amazonaws.com",
    "unidata-nexrad-level2-chunks.s3.amazonaws.com",
    "unidata-nexrad-level3.s3.amazonaws.com",
    "mesonet-nexrad.agron.iastate.edu",
    // Gridded and satellite feeds.
    "noaa-mrms-pds.s3.amazonaws.com",
    "noaa-hrrr-bdp-pds.s3.amazonaws.com",
    "noaa-rap-pds.s3.amazonaws.com",
    "noaa-nam-pds.s3.amazonaws.com",
    "noaa-nbm-grib2-pds.s3.amazonaws.com",
    "noaa-rrfs-ops-pds.s3.amazonaws.com",
    "noaa-goes19.s3.amazonaws.com",
    "noaa-goes18.s3.amazonaws.com",
    "noaa-goes16.s3.amazonaws.com",
    "noaa-gfs-bdp-pds.s3.amazonaws.com",
    "nomads.ncep.noaa.gov",
    "data.ecmwf.int",
    "mrms.ncep.noaa.gov",
    "www.nohrsc.noaa.gov",
    // NWS and friends.
    "api.weather.gov",
    "tgftp.nws.noaa.gov",
    "mapservices.weather.noaa.gov",
    "ftp.cpc.ncep.noaa.gov",
    "www.cpc.ncep.noaa.gov",
    "www.wpc.ncep.noaa.gov",
    "digital.weather.gov",
    "ftp-wpc.ncep.noaa.gov",
    "www.spc.noaa.gov",
    "www.nhc.noaa.gov",
    "www.ndbc.noaa.gov",
    "api.water.noaa.gov",
    "aviationweather.gov",
    "tfr.faa.gov",
    "services.dat.noaa.gov",
    "apps.dat.noaa.gov",
    "mesonet.agron.iastate.edu",
    "weather.uwyo.edu",
    "mping.ou.edu",
    "www.spotternetwork.org",
    "api.open-meteo.com",
    "nominatim.openstreetmap.org",
    "geocoding.geo.census.gov",
    "gibs.earthdata.nasa.gov",
    // MeteoAlarm: the CAP warnings every European met service publishes in common.
    "feeds.meteoalarm.org",
    // European radar.
    "opendata.dwd.de",
    // DWD's WMS: the German radar composites (RV nowcast, WN analysis) as rendered tiles.
    "maps.dwd.de",
    // ECCC's GeoMet WMS: the Canadian 1-km radar composites (rain, snow).
    "geo.weather.gc.ca",
    // EUMETNET OpenRadarData: the ODIM volumes the OPERA network publishes, plus the
    // bucket listing that names the newest one.
    "s3.r1.cloud.eumetsat.int",
    "api.meteogate.eu",
    "www.jma.go.jp",
    "cwaopendata.s3.ap-northeast-1.amazonaws.com",
    // Basemap and imagery tiles.
    "api.mapbox.com",
    "api.maptiler.com",
    "basemaps.cartocdn.com",
    "basemap.nationalmap.gov",
    "server.arcgisonline.com",
    "services3.arcgis.com",
    "tiles.openfreemap.org",
    "tile.openstreetmap.org",
    "a.tile.openstreetmap.fr",
    "a.tile-cyclosm.openstreetmap.fr",
    "a.tile.opentopomap.org",
    // Cameras.
    "weathercams.faa.gov",
    "images.wcams-static.faa.gov",
    "cwwp2.dot.ca.gov",
    "its.txdot.gov",
];

/// The feeds that go stale in seconds. Mirrors `LIVE_HOSTS` in web/_worker.js/proxy-core.js.
const LIVE_HOSTS: &[&str] = &[
    "mesonet-nexrad.agron.iastate.edu", // ONDAS dir.list changes as each volume arrives.
    "unidata-nexrad-level2-chunks.s3.amazonaws.com",
    "api.weather.gov",
    // DWD republishes every `-LATEST-` sweep on a five-minute cycle at a URL that never changes,
    // so the default five-minute TTL can hand out the previous volume for the whole of the next.
    "opendata.dwd.de",
];

/// The archived Level 2 bucket: the same handful of volumes every client on a radar asks for.
const ARCHIVE_BUCKET: &str = "unidata-nexrad-level2.s3.amazonaws.com";

/// How long a proxied response may be reused, in seconds.
///
/// The same policy the edge worker applies (`cacheSeconds`, web/_worker.js/proxy-core.js) — the
/// two are kept in step by `cache_ttls_match_the_edge_worker` below, because a client that gets
/// one answer from the Pages deployment and a different one from `--serve` is a bug that only
/// shows up as a loop that will not advance.
fn cache_seconds(host: &str, query: &str, path: &str) -> u64 {
    if host == "www.jma.go.jp" || host == "cwaopendata.s3.ap-northeast-1.amazonaws.com" { return 60; }
    // Caltrans still URLs stay fixed while the image changes; match the open-card refresh cycle.
    if matches!(host, "cwwp2.dot.ca.gov" | "its.txdot.gov" | "www.spotternetwork.org") {
        return 60;
    }
    if host == "tgftp.nws.noaa.gov" && path.ends_with("/sn.last") {
        return 15;
    }
    // A bucket listing is how the app finds the newest volume — cache that like a live feed or
    // the loop stops advancing.
    if query.contains("list-type=") {
        return 15;
    }
    // A WMS GetMap with no TIME is whatever the layer's default frame happens to be, which turns
    // over every five minutes; one naming a frame is that frame forever.
    if host == "maps.dwd.de" || host == "geo.weather.gc.ca" {
        return if query.contains("TIME=") { 300 } else { 15 };
    }
    // Completed archive objects retain efficient caching; live discovery uses the listing rule.
    if host == ARCHIVE_BUCKET {
        return 3600;
    }
    if LIVE_HOSTS.contains(&host) {
        15
    } else {
        300
    }
}

/// One proxied response, kept for its TTL.
struct ProxyHit {
    at: Instant,
    upstream_age: u64,
    ctype: &'static str,
    /// Shared so the cache holds one copy however many requests are reading it.
    body: std::sync::Arc<Vec<u8>>,
    /// Hashed once at insert, so a client that already holds these bytes can be told so.
    etag: String,
}

impl ProxyHit {
    fn age(&self) -> u64 { self.upstream_age.saturating_add(self.at.elapsed().as_secs()) }
    fn fresh(&self, ttl: u64) -> bool {
        self.at.elapsed() < Duration::from_secs(ttl.saturating_sub(self.upstream_age))
    }
}

/// A cheap content hash. Not a checksum anyone trusts — an ETag only has to change when the bytes
/// change, and this is compared against a value we ourselves issued.
fn etag_of(body: &[u8]) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    body.len().hash(&mut h);
    body.hash(&mut h);
    format!("\"{:016x}\"", h.finish())
}

/// Counters behind the `hookecho_proxy_cache_*` metrics.
static PROXY_HITS: AtomicU64 = AtomicU64::new(0);
static PROXY_MISSES: AtomicU64 = AtomicU64::new(0);

/// Nothing bigger than this comes back through the proxy. An archive volume is a few MB; this is
/// generous for every feed on the list and still bounds a hostile or broken upstream.
const PROXY_MAX_BYTES: usize = 64 * 1024 * 1024;
const GOES_PROXY_MAX_BYTES: usize = 96 * 1024 * 1024;

fn proxy_client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(wxdata::net::FEED_TIMEOUT)
        .build()
        .expect("proxy HTTP client")
}

fn proxy_max_bytes(host: &str) -> usize {
    if host.starts_with("noaa-goes") { GOES_PROXY_MAX_BYTES } else { PROXY_MAX_BYTES }
}

#[derive(Debug, PartialEq)]
enum RegionalRadarRequest {
    Status,
    Catalog(String),
    Grid(chrono::DateTime<chrono::Utc>),
}

#[cfg(test)]
mod regional_radar_tests {
    use super::*;

    #[test]
    fn accepts_only_explicit_recent_catalog_and_observation_times() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-11-05T00:00:00Z").unwrap().with_timezone(&chrono::Utc);
        assert_eq!(regional_radar_request("/regional-radar/status", "", now), Some(RegionalRadarRequest::Status));
        assert_eq!(regional_radar_request("/regional-radar/kma/catalog", "day=20261105", now), Some(RegionalRadarRequest::Catalog("20261105".into())));
        assert!(matches!(regional_radar_request("/regional-radar/kma/grid", "time=202611050855", now), Some(RegionalRadarRequest::Grid(_))));
        for query in ["time=202611050857", "time=202602300000", "time=202611010000", "time=202611050855&authKey=caller", "time=202611050855&time=202611050855", "time=../bad"] {
            assert!(regional_radar_request("/regional-radar/kma/grid", query, now).is_none());
        }
        assert!(regional_radar_request("/regional-radar/arbitrary", "", now).is_none());
    }

    #[test]
    fn regional_routes_require_get_without_changing_other_routes() {
        assert!(!regional_radar_bad_method("GET", "/regional-radar/status"));
        assert!(regional_radar_bad_method("POST", "/regional-radar/kma/grid"));
        assert!(regional_radar_bad_method("HEAD", "/regional-radar/status"));
        assert!(!regional_radar_bad_method("POST", "/status.json"));
    }

    #[test]
    fn catalog_output_removes_credentials_headers_and_unknown_content() {
        let body = b"AUTHKEY=private%26key%3Dsecret\n# server header\nRDR_CMP_HSR_EXT_202611050855.bin.gz\n";
        assert_eq!(regional_radar_catalog(body).unwrap(), b"RDR_CMP_HSR_EXT_202611050855.bin.gz\n");
        assert!(regional_radar_catalog(b"AUTHKEY=private%26key%3Dsecret").unwrap().is_empty());
    }

    #[test]
    fn upstream_urls_are_fixed_and_keys_are_encoded_only_for_kma() {
        let request = RegionalRadarRequest::Catalog("20261105".into());
        let cloud = regional_radar_upstream(&request, None).unwrap();
        assert_eq!(cloud, "https://app.hookecho.io/regional-radar/kma/catalog?day=20261105");
        let url = reqwest::Url::parse(&regional_radar_upstream(&request, Some("private&key=secret")).unwrap()).unwrap();
        assert_eq!(url.host_str(), Some("apihub.kma.go.kr"));
        assert_eq!(url.query_pairs().find(|(name, _)| name == "authKey").unwrap().1, "private&key=secret");
        assert!(url.query_pairs().all(|(name, _)| ["tm", "cmp", "authKey"].contains(&name.as_ref())));
        assert!(regional_radar_upstream(&RegionalRadarRequest::Status, Some("key")).is_none());
    }
}

fn regional_radar_bad_method(method: &str, path: &str) -> bool {
    path.starts_with("/regional-radar/") && method != "GET"
}

/// The public catalog contains only validated observed filenames, never arbitrary upstream
/// headers or error text (which can contain an encoded credential under any parameter casing).
fn regional_radar_catalog(body: &[u8]) -> anyhow::Result<Vec<u8>> {
    wxdata::world_radar::parse_kma_frames(body)?; // Enforce UTF-8, size and advertised time limits.
    let text = std::str::from_utf8(body)?;
    let mut names = Vec::new();
    for segment in text.split("RDR_CMP_HSR_").skip(1) {
        let suffix = segment.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
            .next().unwrap_or_default();
        let name = format!("RDR_CMP_HSR_{suffix}");
        if !wxdata::world_radar::parse_kma_frames(name.as_bytes())?.is_empty() {
            names.push(name);
        }
    }
    names.sort_unstable();
    names.dedup();
    Ok(names.into_iter().map(|name| name + "\n").collect::<String>().into_bytes())
}

fn regional_radar_request(path: &str, query: &str, now: chrono::DateTime<chrono::Utc>) -> Option<RegionalRadarRequest> {
    use chrono::NaiveDateTime;
    if path == "/regional-radar/status" && query.is_empty() { return Some(RegionalRadarRequest::Status); }
    let (parameter, length) = match path {
        "/regional-radar/kma/catalog" => ("day", 8),
        "/regional-radar/kma/grid" => ("time", 12),
        _ => return None,
    };
    let (name, value) = query.split_once('=')?;
    if name != parameter || value.len() != length || !value.bytes().all(|b| b.is_ascii_digit()) { return None; }
    let stamp = if length == 8 { format!("{value}0000") } else { value.to_owned() };
    let local = NaiveDateTime::parse_from_str(&stamp, "%Y%m%d%H%M").ok()?;
    let time = local.and_utc() - chrono::Duration::hours(9);
    if time.timestamp().rem_euclid(300) != 0 || time > now + chrono::Duration::minutes(1)
        || time < now - chrono::Duration::hours(if length == 8 { 72 } else { 48 }) { return None; }
    Some(if length == 8 { RegionalRadarRequest::Catalog(value.to_owned()) } else { RegionalRadarRequest::Grid(time) })
}

fn regional_radar_upstream(request: &RegionalRadarRequest, key: Option<&str>) -> Option<String> {
    let base = if key.is_some() { "https://apihub.kma.go.kr" } else { "https://app.hookecho.io" };
    let (path, params) = match (request, key.is_some()) {
        (RegionalRadarRequest::Status, false) => ("/regional-radar/status", Vec::new()),
        (RegionalRadarRequest::Status, true) => return None,
        (RegionalRadarRequest::Catalog(day), false) => ("/regional-radar/kma/catalog", vec![("day", day.clone())]),
        (RegionalRadarRequest::Grid(time), false) => ("/regional-radar/kma/grid", vec![("time", wxdata::world_radar::kma_time_parameter(*time))]),
        (RegionalRadarRequest::Catalog(day), true) => ("/api/typ01/url/rdr_cmp_file_list.php", vec![("cmp", "HSR".into()), ("tm", day.clone())]),
        (RegionalRadarRequest::Grid(time), true) => ("/api/typ01/cgi-bin/url/nph-rdr_cmp1_api", vec![
            ("cmp", "HSR".into()), ("tm", wxdata::world_radar::kma_time_parameter(*time)),
            ("qcd", "MSK".into()), ("obs", "ECHO".into()), ("map", "HB".into()), ("disp", "A".into()),
        ]),
    };
    let mut url = reqwest::Url::parse(&format!("{base}{path}")).ok()?;
    if !params.is_empty() || key.is_some() {
        let mut query = url.query_pairs_mut();
        for (name, value) in params { query.append_pair(name, &value); }
        if let Some(key) = key { query.append_pair("authKey", key); }
    }
    Some(url.into())
}

/// Uses the existing server authorization gate and bounded response cache. When this host has
/// no KMA key it can use the fixed HookEcho gateway; it never becomes an arbitrary URL proxy.
fn regional_radar(server: &Server, path: &str, query: &str, if_none_match: Option<&str>) -> Reply {
    let Some(request) = regional_radar_request(path, query, chrono::Utc::now()) else {
        return ("400 Bad Request", "application/json", br#"{"error":"invalid regional radar request"}"#.to_vec()).into();
    };
    let configured = std::env::var("KMA_API_KEY").ok()
        .map(|key| key.trim().to_owned()).filter(|key| (8..=512).contains(&key.len()));
    if request == RegionalRadarRequest::Status && configured.is_some() {
        return ("200 OK", "application/json", br#"{"kma":true}"#.to_vec()).into();
    }
    let Some(url) = regional_radar_upstream(&request, configured.as_deref()) else {
        return ("503 Service Unavailable", "application/json", br#"{"error":"KMA is unavailable"}"#.to_vec()).into();
    };
    let ttl = match request { RegionalRadarRequest::Status => 0, RegionalRadarRequest::Catalog(_) => 120, RegionalRadarRequest::Grid(_) => 1800 };
    let cache_key = format!("regional:{}:{path}?{query}", configured.is_some());
    if ttl > 0 {
        let hit = server.proxy_cache.lock().unwrap().get(&cache_key)
            .filter(|hit| hit.fresh(ttl))
            .map(|hit| (hit.ctype, hit.body.clone(), hit.etag.clone(), hit.age()));
        if let Some((ctype, body, etag, age)) = hit { return proxy_reply(ctype, body, etag, ttl, age, if_none_match); }
    }
    let limit = match request { RegionalRadarRequest::Status => 1024, RegionalRadarRequest::Catalog(_) => 1024 * 1024, RegionalRadarRequest::Grid(_) => wxdata::world_radar::KMA_MAX_BYTES };
    let fetched = server.rt.block_on(async {
        tokio::time::timeout(wxdata::net::FEED_TIMEOUT, fetch_capped(&server.proxy_http, &url, limit)).await?
    });
    // Do not log `url` or the reqwest error: both can contain the server-side authKey.
    let (_, mut body, upstream_age) = match fetched {
        Ok(response) => response,
        Err(error) => return proxy_error_reply(&error, "503 Service Unavailable"),
    };
    if matches!(request, RegionalRadarRequest::Catalog(_)) {
        let Ok(catalog) = regional_radar_catalog(&body) else {
            return ("502 Bad Gateway", "application/json", br#"{"error":"KMA returned an invalid radar response"}"#.to_vec()).into();
        };
        body = catalog;
    }
    let valid = std::str::from_utf8(&body).ok().is_some_and(|text| {
        !text.as_bytes().windows(7).any(|name| name.eq_ignore_ascii_case(b"authkey"))
            && !text.as_bytes().windows(10).any(|name| name.eq_ignore_ascii_case(b"servicekey"))
            && !configured.as_ref().is_some_and(|key| text.contains(key)) && match &request {
            RegionalRadarRequest::Status => serde_json::from_str::<serde_json::Value>(text).ok()
                .is_some_and(|status| status.get("kma").is_some_and(serde_json::Value::is_boolean)),
            RegionalRadarRequest::Catalog(_) => !text.contains('<') && wxdata::world_radar::parse_kma_frames(&body).is_ok(),
            RegionalRadarRequest::Grid(time) => wxdata::world_radar::parse_kma_grid(&body, *time).is_ok(),
        }
    });
    if !valid {
        return ("502 Bad Gateway", "application/json", br#"{"error":"KMA returned an invalid radar response"}"#.to_vec()).into();
    }
    if request == RegionalRadarRequest::Status {
        // Re-serialize the single public boolean rather than forwarding arbitrary provider fields.
        let status: serde_json::Value = serde_json::from_slice(&body).unwrap();
        return ("200 OK", "application/json", serde_json::json!({ "kma": status["kma"] }).to_string().into_bytes()).into();
    }
    let body = Arc::new(body);
    let etag = etag_of(&body);
    let ctype = "text/plain; charset=utf-8";
    let mut cache = server.proxy_cache.lock().unwrap();
    cache.put(cache_key, ProxyHit { at: Instant::now(), upstream_age, ctype, body: body.clone(), etag: etag.clone() });
    while cache.iter().map(|(_, hit)| hit.body.len()).sum::<usize>() > PROXY_CACHE_BYTES && cache.len() > 1 { cache.pop_lru(); }
    drop(cache);
    proxy_reply(ctype, body, etag, ttl, upstream_age, if_none_match)
}

/// Only hourly OPERA listings and their ODIM objects on this shared S3 host.
/// Keep in sync with web/_worker.js/proxy-core.js.
fn opera_request(path: &str, query: &str) -> bool {
    let listing = path == "openradar-24h";
    let Some(key) = (if listing {
        query.strip_prefix("list-type=2&prefix=")
    } else {
        path.strip_prefix("openradar-24h/").filter(|_| query.is_empty())
    }) else { return false };
    let Some((dir, file)) = key.rsplit_once('/') else { return false };
    let Some((nod, suffix)) = file.split_once('@') else { return false };
    let parts: Vec<_> = dir.split('/').collect();
    let digits = |s: &str, len| s.len() == len && s.bytes().all(|c| c.is_ascii_digit());
    let [y, m, d, rest @ ..] = parts.as_slice() else { return false };
    if !digits(y, 4) || !digits(m, 2) || !digits(d, 2) { return false; }
    match rest {
        ["OPERA", "COMP"] if nod == "OPERA" => {}
        [country, site, "PVOL" | "SCAN"] if country.len() == 2 && country.bytes().all(|c| c.is_ascii_uppercase())
            && *site == nod && matches!(nod.len(), 4 | 5)
            && nod.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) => {}
        _ => return false,
    }
    let Some(time) = suffix.strip_prefix(&format!("{y}{m}{d}T")) else { return false };
    if listing { return digits(time, 2); }
    let Some((hhmm, fields)) = time.split_once('@') else { return false };
    if !digits(hhmm, 4) { return false; }
    if nod == "OPERA" { return fields == "0@DBZH.h5"; }
    let Some((angles, moments)) = fields.strip_suffix(".h5").and_then(|s| s.split_once('@')) else { return false };
    !angles.is_empty() && angles.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-'))
        && !moments.is_empty() && moments.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
}

/// `GET /proxy/{host}/{rest}` → `https://{host}/{rest}`, for the browser build.
///
/// The trust boundary, in four rules: the host must be in [`ALLOWED_HOSTS`] exactly, only GET is
/// ever issued upstream (this server never speaks another method), no client header reaches the
/// upstream except a validated model byte range, and the response is capped and stripped down to
/// a known content type. Same-origin by construction, so no CORS header of our own is needed.
fn proxy(server: &Server, path: &str, query: &str, if_none_match: Option<&str>, range: Option<&str>) -> Reply {
    let forbidden = |why: &str| -> Reply {
        log::warn!("proxy refused {path}: {why}");
        (
            "403 Forbidden",
            "application/json",
            br#"{"error":"host not proxyable"}"#.to_vec(),
        )
            .into()
    };
    let Some((host, rest)) = path["/proxy/".len()..].split_once('/') else {
        return forbidden("no path after host");
    };
    if !ALLOWED_HOSTS.contains(&host) {
        return forbidden("host not in allowlist");
    }
    if host == "s3.r1.cloud.eumetsat.int" && !opera_request(rest, query) {
        return forbidden("unsupported OPERA request");
    }
    let lookup_path = match host {
        "geocoding.geo.census.gov" => Some("geocoder/locations/onelineaddress"),
        "nominatim.openstreetmap.org" => Some("search"),
        _ => None,
    };
    if let Some(lookup_path) = lookup_path {
        if rest != lookup_path {
            return forbidden("unsupported address lookup path");
        }
        let url = format!("https://{host}/{rest}?{query}");
        // An individual address can be sensitive. Keep it out of the shared feed cache and logs.
        return match server.rt.block_on(fetch_capped(&server.proxy_http, &url, 64 * 1024)) {
            Ok((ctype, body, _)) => Reply {
                status: "200 OK",
                ctype,
                body,
                headers: vec![("Cache-Control", "private, no-store".into())],
            },
            Err(error) => proxy_error_reply(&error, "502 Bad Gateway"),
        };
    }
    // Browsers may attach a Range header while resuming a small cached object. For ordinary
    // feeds, strip it and serve the capped whole object; only model GRIB hosts need byte ranges.
    if let Some(range) = range.filter(|_| model_range_host(host)) {
        if !valid_model_range(host, range) {
            return forbidden("invalid model byte range");
        }
        let url = if query.is_empty() { format!("https://{host}/{rest}") } else { format!("https://{host}/{rest}?{query}") };
        return match server.rt.block_on(fetch_capped_range(&server.proxy_http, &url, range)) {
            Ok((ctype, body, content_range)) => Reply {
                status: "206 Partial Content",
                ctype,
                body,
                headers: vec![("Content-Range", content_range)],
            },
            Err(e) => {
                log::warn!("proxy range fetch of {url} failed: {e}");
                proxy_error_reply(&e, "502 Bad Gateway")
            }
        };
    }
    let url = if query.is_empty() {
        format!("https://{host}/{rest}")
    } else {
        format!("https://{host}/{rest}?{query}")
    };

    let ttl = cache_seconds(host, query, rest);
    // Cloned out from under the lock: an upstream fetch must not be holding the cache shut, and
    // the clone is an `Arc` bump, not the body.
    let hit = {
        let mut cache = server.proxy_cache.lock().unwrap();
        cache
            .get(&url)
            .filter(|h| h.fresh(ttl))
            .map(|h| (h.ctype, h.body.clone(), h.etag.clone(), h.age()))
    };
    if let Some((ctype, body, etag, age)) = hit {
        PROXY_HITS.fetch_add(1, Ordering::Relaxed);
        return proxy_reply(ctype, body, etag, ttl, age, if_none_match);
    }

    PROXY_MISSES.fetch_add(1, Ordering::Relaxed);
    match server.rt.block_on(fetch_capped(&server.proxy_http, &url, proxy_max_bytes(host))) {
        Ok((ctype, body, upstream_age)) => {
            let body = std::sync::Arc::new(body);
            let etag = etag_of(&body);
            let mut cache = server.proxy_cache.lock().unwrap();
            cache.put(
                url,
                ProxyHit {
                    at: Instant::now(),
                    upstream_age,
                    ctype,
                    body: body.clone(),
                    etag: etag.clone(),
                },
            );
            // ponytail: re-sums the held bytes per insert. At 64 entries that is 64 adds; a
            // running total would have to be kept correct across every eviction path instead.
            while cache.iter().map(|(_, h)| h.body.len()).sum::<usize>() > PROXY_CACHE_BYTES
                && cache.len() > 1
            {
                cache.pop_lru();
            }
            drop(cache);
            proxy_reply(ctype, body, etag, ttl, upstream_age, if_none_match)
        }
        Err(e) => {
            log::warn!("proxy fetch of {url} failed: {e}");
            proxy_error_reply(&e, "502 Bad Gateway")
        }
    }
}

fn model_range_host(host: &str) -> bool {
    const HOSTS: &[&str] = &[
        "noaa-gfs-bdp-pds.s3.amazonaws.com",
        "noaa-hrrr-bdp-pds.s3.amazonaws.com",
        "noaa-rap-pds.s3.amazonaws.com",
        "noaa-nam-pds.s3.amazonaws.com",
        "noaa-nbm-grib2-pds.s3.amazonaws.com",
        "noaa-rrfs-ops-pds.s3.amazonaws.com",
        "nomads.ncep.noaa.gov",
    ];
    HOSTS.contains(&host)
}

fn valid_model_range(host: &str, range: &str) -> bool {
    let Some((start, end)) = range.strip_prefix("bytes=").and_then(|s| s.split_once('-')) else {
        return false;
    };
    let Ok(start) = start.parse::<u64>() else {
        return false;
    };
    let end = if end.is_empty() {
        None
    } else {
        match end.parse::<u64>() {
            Ok(end) => Some(end),
            Err(_) => return false,
        }
    };
    model_range_host(host)
        && end.is_none_or(|end| end >= start && end - start < PROXY_MAX_BYTES as u64)
}

async fn fetch_capped_range(
    http: &reqwest::Client,
    url: &str,
    range: &str,
) -> anyhow::Result<(&'static str, Vec<u8>, String)> {
    let mut resp = http
        .get(url)
        .header(reqwest::header::USER_AGENT, wxdata::alerts::USER_AGENT)
        .header(reqwest::header::RANGE, range)
        .send()
        .await?;
    check_proxy_status(&resp)?;
    anyhow::ensure!(
        resp.status() == reqwest::StatusCode::PARTIAL_CONTENT,
        "upstream ignored byte range"
    );
    let ctype = proxy_content_type(
        resp.headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or(""),
    );
    let content_range = resp
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        anyhow::ensure!(
            body.len() + chunk.len() <= PROXY_MAX_BYTES,
            "response over cap"
        );
        body.extend_from_slice(&chunk);
    }
    Ok((ctype, body, content_range))
}

#[derive(Debug)]
struct UpstreamBackoff {
    status: &'static str,
    retry_after: u64,
}

impl std::fmt::Display for UpstreamBackoff {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "upstream returned {}", self.status)
    }
}
impl std::error::Error for UpstreamBackoff {}

fn retry_after_seconds(value: Option<&str>, now: chrono::DateTime<chrono::Utc>) -> u64 {
    let Some(value) = value.map(str::trim).filter(|value| value.len() <= 128 && !value.contains(['\r', '\n'])) else { return 30; };
    if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
        return value.parse::<u64>().unwrap_or(u64::MAX).min(86_400);
    }
    let date = chrono::DateTime::parse_from_rfc2822(value).map(|date| date.with_timezone(&chrono::Utc)).ok()
        .or_else(|| ["%A, %d-%b-%y %H:%M:%S GMT", "%a %b %e %H:%M:%S %Y"].into_iter()
            .find_map(|format| chrono::NaiveDateTime::parse_from_str(value, format).ok().map(|date| date.and_utc())));
    date.map_or(30, |date| (date - now).num_seconds().clamp(0, 86_400) as u64)
}

// An unpublished inventory is expected while a model cycle is being posted. Forward
// that status only for inventory URLs so clients can locate the last complete cycle.
fn missing_model_index(status: reqwest::StatusCode, url: &reqwest::Url) -> bool {
    status == reqwest::StatusCode::NOT_FOUND && url.path().ends_with(".idx")
        && url.host_str().is_some_and(model_range_host)
}

#[derive(Debug)]
struct MissingModelIndex;
impl std::fmt::Display for MissingModelIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("model inventory not published")
    }
}
impl std::error::Error for MissingModelIndex {}

fn check_proxy_status(response: &reqwest::Response) -> anyhow::Result<()> {
    if missing_model_index(response.status(), response.url()) {
        return Err(MissingModelIndex.into());
    }
    let status = match response.status().as_u16() {
        429 => Some("429 Too Many Requests"),
        503 => Some("503 Service Unavailable"),
        _ => None,
    };
    if let Some(status) = status {
        return Err(UpstreamBackoff {
            status,
            retry_after: retry_after_seconds(response.headers().get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok()), chrono::Utc::now()),
        }.into());
    }
    anyhow::ensure!(response.status().is_success(), "upstream returned {}", response.status());
    Ok(())
}

fn proxy_error_reply(error: &anyhow::Error, fallback: &'static str) -> Reply {
    let fallback = if error.is::<MissingModelIndex>() { "404 Not Found" } else { fallback };
    let backoff = error.downcast_ref::<UpstreamBackoff>();
    let mut headers = vec![("Cache-Control", "no-store".into())];
    if let Some(backoff) = backoff { headers.push(("Retry-After", backoff.retry_after.to_string())); }
    Reply {
        status: backoff.map_or(fallback, |backoff| backoff.status),
        ctype: "application/json",
        body: br#"{"error":"upstream fetch failed"}"#.to_vec(),
        headers,
    }
}

/// The response for a proxied body, 304 if the client already holds it.
///
/// The client's `If-None-Match` is compared here and never forwarded — the upstream call is the
/// same header-free GET it has always been, which is the rule the whole proxy is built on.
fn proxy_reply(
    ctype: &'static str,
    body: std::sync::Arc<Vec<u8>>,
    etag: String,
    ttl: u64,
    age: u64,
    if_none_match: Option<&str>,
) -> Reply {
    let headers = vec![
        ("Cache-Control", format!("public, max-age={ttl}")),
        ("Age", age.to_string()),
        ("ETag", etag.clone()),
    ];
    if if_none_match.is_some_and(|t| t.split(',').any(|t| t.trim() == etag)) {
        return Reply {
            status: "304 Not Modified",
            ctype,
            body: Vec::new(),
            headers,
        };
    }
    Reply {
        status: "200 OK",
        ctype,
        // The bytes are handed to one socket; the cache keeps its own copy through the `Arc`.
        body: (*body).clone(),
        headers,
    }
}

// Cache metadata describes HTTP reuse only, never the weather observation's age.
fn upstream_cache_age(headers: &reqwest::header::HeaderMap, now: chrono::DateTime<chrono::Utc>, transfer: Duration) -> u64 {
    let age = headers.get(reqwest::header::AGE).and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
        .map(|value| value.parse::<u64>().unwrap_or(u64::MAX)).unwrap_or(0);
    let apparent = headers.get(reqwest::header::DATE).and_then(|value| value.to_str().ok())
        .and_then(|value| chrono::DateTime::parse_from_rfc2822(value).ok())
        .map(|date| now.signed_duration_since(date).num_seconds().max(0) as u64).unwrap_or(0);
    age.saturating_add(transfer.as_secs()).max(apparent)
}

/// One upstream GET, no inherited headers, stopped at the host's byte cap mid-stream.
async fn fetch_capped(
    http: &reqwest::Client,
    url: &str,
    limit: usize,
) -> anyhow::Result<(&'static str, Vec<u8>, u64)> {
    let requested = Instant::now();
    let mut req = http
        .get(url)
        .header(reqwest::header::USER_AGENT, wxdata::alerts::USER_AGENT);
    // The public FAA WeatherCams API checks its own site's Referer. The browser's header is
    // deliberately not forwarded; this fixed value is only for our allowlisted FAA host.
    if url.starts_with("https://weathercams.faa.gov/") {
        req = req.header(reqwest::header::REFERER, "https://weathercams.faa.gov/");
    }
    let mut resp = req.send().await?;
    check_proxy_status(&resp)?;
    anyhow::ensure!(resp.status() == reqwest::StatusCode::OK, "upstream returned an incomplete object");
    let ctype = proxy_content_type(
        resp.headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or(""),
    );
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if body.len() + chunk.len() > limit {
            anyhow::bail!("response over {limit} bytes");
        }
        body.extend_from_slice(&chunk);
    }
    let age = upstream_cache_age(resp.headers(), chrono::Utc::now(), requested.elapsed());
    Ok((ctype, body, age))
}

/// An upstream `Content-Type` mapped onto one of ours. The upstream header is remote text going
/// into our response headers, so it is matched against a fixed set rather than copied — a copied
/// `\r\n` would let an upstream write headers of its own.
fn proxy_content_type(upstream: &str) -> &'static str {
    match upstream.split(';').next().unwrap_or("").trim() {
        "application/json" | "application/geo+json" => "application/json",
        "application/xml" | "text/xml" | "application/vnd.google-earth.kml+xml" => "application/xml",
        "text/plain" => "text/plain; charset=utf-8",
        // HTML is deliberately downgraded: proxied bytes are served from our own origin, and no
        // feed on the list needs a page that a browser will execute.
        "text/html" => "text/plain; charset=utf-8",
        "image/png" => "image/png",
        "image/jpeg" => "image/jpeg",
        "image/webp" => "image/webp",
        "application/x-protobuf" | "application/vnd.mapbox-vector-tile" => "application/x-protobuf",
        _ => "application/octet-stream",
    }
}

/// The page `/` serves when there is no `--web-root`: a dashboard rather than a list of links.
///
/// Everything on it comes from the endpoints below it — the radar render, the conditions and the
/// alerts — and it refreshes itself, so a spare monitor on the wall stays current without anyone
/// touching it.
///
/// The rows are built from `/status.json` in the browser with `textContent`, never by pasting
/// JSON into HTML: a spot name is whatever the user typed into the marker dialog, and this page
/// is served from the same origin as the token'd endpoints.
///
// ponytail: one page, no framework, no build step — it is served as a string literal from the
// binary. If it ever wants charts, it wants `--web-root` and the real app instead.
fn index(server: &Server) -> String {
    // The nearest radar to home, so the picture is of somewhere the user cares about.
    let home = server
        .spots
        .iter()
        .find(|s| s.home)
        .or_else(|| server.spots.first());
    let site = match home {
        Some(spot) => crate::geo::nearest_site_id(spot.lon, spot.lat).unwrap_or_default(),
        None => "KTLX".to_string(),
    };
    let radar_links = if !site.is_empty() && wxdata::sites::is_nexrad(&site) {
        format!(r#"<a href="/cells.json?site={site}">cells</a> · <a href="/loop.gif?site={site}">loop</a> · "#)
    } else {
        String::new()
    };
    let version = env!("CARGO_PKG_VERSION");
    format!(
        r##"<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>HookEcho</title>
<!-- No icon to serve, and without this the browser asks for /favicon.ico on every load and logs
     the 404 it gets. -->
<link rel="icon" href="data:,">
<style>
:root {{ color-scheme: dark; }}
body {{ margin:0; font:15px/1.5 system-ui,sans-serif; background:#0e1116; color:#e6edf3;
  display:grid; grid-template-columns:minmax(320px,1fr) minmax(280px,420px); gap:16px; padding:16px; }}
@media (max-width:800px) {{ body {{ grid-template-columns:1fr; }} }}
h1 {{ font-size:16px; margin:0 0 8px; font-weight:600; letter-spacing:.02em; }}
img {{ width:100%; border-radius:10px; display:block; background:#161b22; }}
img[hidden] {{ display:none; }}
.card {{ background:#161b22; border:1px solid #21262d; border-radius:10px; padding:12px; margin-bottom:12px; }}
.spot {{ font-weight:600; }}
.cond {{ color:#9aa7b4; }}
.alert {{ margin-top:6px; padding:6px 8px; border-radius:6px; background:#3d1d1d; border-left:3px solid #f85149; }}
.alert.warn {{ background:#3d3319; border-left-color:#d29922; }}
.cell {{ margin-top:6px; color:#9aa7b4; }}
footer {{ grid-column:1/-1; color:#6e7681; font-size:13px; }}
a {{ color:#58a6ff; }}
</style>
<main>
  <h1>Radar — <span id="site">{site}</span></h1>
  <img id="radar" alt="radar">
</main>
<aside>
  <h1>Conditions</h1>
  <div id="spots"><div class="card">loading…</div></div>
</aside>
<footer>
  hookecho {version} · <span id="when">—</span> ·
  <a href="/status.json">status</a> · {radar_links}<a href="/health.json">health</a> ·
  <a href="/metrics">metrics</a>
</footer>
<script>
// A token'd server is reached with `?token=`; every fetch this page makes has to carry it too.
const token = new URLSearchParams(location.search).get("token");
const q = (path, extra) => path + (path.includes("?") ? "&" : "?") +
  (token ? "token=" + encodeURIComponent(token) + "&" : "") + extra;
const site = document.getElementById("site").textContent;

function radar() {{
  if (!site) {{
    document.getElementById("radar").hidden = true;
    document.getElementById("site").textContent = "No nearby native radar — use Worldwide radar in the app";
    return;
  }}
  // The server caches a render for five minutes; the cache-buster is what stops the browser
  // holding on to it for longer than that.
  document.getElementById("radar").src = q("/snapshot.png", "site=" + site + "&size=900&t=" + Date.now());
}}

function row(s) {{
  const card = document.createElement("div");
  card.className = "card";
  const name = document.createElement("div");
  name.className = "spot";
  name.textContent = s.name;
  card.append(name);
  const bits = [];
  if (s.temp_f != null) bits.push(Math.round(s.temp_f) + "°F");
  if (s.dewpoint_f != null) bits.push("dew " + Math.round(s.dewpoint_f) + "°");
  if (s.wind_kt != null) bits.push((s.wind_dir || "") + " " + Math.round(s.wind_kt) + " kt");
  const cond = document.createElement("div");
  cond.className = "cond";
  cond.textContent = bits.length ? bits.join(" · ") : "no observations";
  card.append(cond);
  for (const a of s.alerts || []) {{
    const el = document.createElement("div");
    el.className = "alert" + (a.escalation > 0 ? "" : " warn");
    el.textContent = a.event + (a.until ? " until " + a.until : "");
    card.append(el);
  }}
  if (s.nearest_cell) {{
    const c = document.createElement("div");
    c.className = "cell";
    c.textContent = "storm " + s.nearest_cell.id + " " + Math.round(s.nearest_cell.distance_km) +
      " km at " + Math.round(s.nearest_cell.bearing_deg) + "°";
    card.append(c);
  }}
  return card;
}}

async function refresh() {{
  const box = document.getElementById("spots");
  try {{
    const r = await fetch(q("/status.json", ""));
    if (!r.ok) throw new Error(r.status + "");
    const report = await r.json();
    box.replaceChildren(...report.map(row));
    document.getElementById("when").textContent = new Date().toLocaleTimeString();
  }} catch (e) {{
    // A failed poll must not blank the last good answer — a stale reading beats an empty page.
    document.getElementById("when").textContent = "offline (" + e.message + ")";
  }}
}}

radar();
refresh();
// The answers behind these are cached for a minute and five minutes; polling faster only spends
// the browser's battery.
setInterval(refresh, 60000);
setInterval(radar, 300000);
</script>
</html>"##
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_refresh_shares_results_and_backs_off_on_failure() {
        let cache = StatusCache::default();
        assert!(cache.get("/status.json", || anyhow::bail!("offline")).is_err());
        assert!(cache.get("/obs.json", || panic!("duplicate retry")).is_err());
        cache.state.lock().unwrap().failed = None;
        assert_eq!(cache.get("/status.json", || Ok(vec![])).unwrap(), b"[]");
        assert_eq!(cache.get("/alerts.json", || panic!("duplicate fetch")).unwrap(), b"[]");
        cache.readers.store(4, Ordering::Relaxed);
        assert!(cache.get("/status.json", || panic!("over capacity")).is_err());
    }

    #[test]
    fn proxy_retry_after_is_bounded_and_accepts_http_dates() {
        let now = "1994-11-06T08:49:00Z".parse().unwrap();
        for (value, expected) in [(None, 30), (Some(""), 30), (Some("bad"), 30),
            (Some("-2"), 30), (Some("1.5"), 30), (Some("0"), 0), (Some(" 37 "), 37),
            (Some("99999999999999999999999999"), 86_400),
            (Some("Sun, 06 Nov 1994 08:49:37 GMT"), 37),
            (Some("Sunday, 06-Nov-94 08:49:37 GMT"), 37),
            (Some("Sun Nov  6 08:49:37 1994"), 37),
            (Some("Sun, 06 Nov 1994 08:00:00 GMT"), 0),
            (Some("Tue, 08 Nov 1994 08:49:37 GMT"), 86_400)] {
            assert_eq!(retry_after_seconds(value, now), expected, "{value:?}");
        }
        let reply = proxy_error_reply(&anyhow::anyhow!("private upstream URL and body"), "502 Bad Gateway");
        assert_eq!(reply.status, "502 Bad Gateway");
        assert_eq!(reply.headers, [("Cache-Control", "no-store".into())]);
        assert_eq!(reply.body, br#"{"error":"upstream fetch failed"}"#);
    }

    #[test]
    fn unpublished_inventory_is_not_a_gateway_error() {
        let url = reqwest::Url::parse("https://noaa-nbm-grib2-pds.s3.amazonaws.com/qmd.grib2.idx").unwrap();
        assert!(missing_model_index(reqwest::StatusCode::NOT_FOUND, &url));
        assert!(!missing_model_index(reqwest::StatusCode::BAD_GATEWAY, &url));
        assert!(!missing_model_index(reqwest::StatusCode::NOT_FOUND, &url.join("qmd.grib2").unwrap()));
        let reply = proxy_error_reply(&MissingModelIndex.into(), "502 Bad Gateway");
        assert_eq!(reply.status, "404 Not Found");
        assert_eq!(reply.headers, [("Cache-Control", "no-store".into())]);
    }

    #[test]
    fn proxy_backoff_survives_full_and_range_fetches_without_upstream_body() {
        use std::io::{Read, Write};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let upstream = std::thread::spawn(move || {
            for status in ["429 Too Many Requests", "503 Service Unavailable"] {
                for _ in 0..2 {
                    let (mut connection, _) = listener.accept().unwrap();
                    let mut request = [0; 1024];
                    assert!(connection.read(&mut request).unwrap() > 0);
                    // No body arrives: status handling must finish without waiting for it.
                    write!(connection, "HTTP/1.1 {status}\r\nRetry-After: 60\r\nContent-Length: 999999999\r\nConnection: close\r\n\r\n").unwrap();
                }
            }
        });
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let http = proxy_client();
        for status in ["429 Too Many Requests", "503 Service Unavailable"] {
            let errors = [
                runtime.block_on(fetch_capped(&http, &url, 1024)).unwrap_err(),
                runtime.block_on(fetch_capped_range(&http, &url, "bytes=0-3")).unwrap_err(),
            ];
            for error in errors {
                let reply = proxy_error_reply(&error, "502 Bad Gateway");
                assert_eq!(reply.status, status);
                assert_eq!(reply.headers, [("Cache-Control", "no-store".into()), ("Retry-After", "60".into())]);
                assert_eq!(reply.body, br#"{"error":"upstream fetch failed"}"#);
            }
        }
        upstream.join().unwrap();
    }

    #[test]
    fn proxy_does_not_follow_upstream_redirects() {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let destination = url.clone();
        let upstream = std::thread::spawn(move || {
            let (mut connection, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            assert!(connection.read(&mut request).unwrap() > 0);
            write!(
                connection,
                "HTTP/1.1 302 Found\r\nLocation: {destination}/next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            ).unwrap();
            listener.set_nonblocking(true).unwrap();
            let until = Instant::now() + Duration::from_millis(200);
            while Instant::now() < until {
                if listener.accept().is_ok() { return true; }
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        assert!(runtime.block_on(fetch_capped(&proxy_client(), &url, 1024)).is_err());
        assert!(!upstream.join().unwrap(), "proxy followed the redirect");
    }

    #[test]
    fn proxy_rejects_unsolicited_partial_objects_but_preserves_requested_ranges() {
        use std::io::{Read, Write};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let upstream = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut connection, _) = listener.accept().unwrap();
                let mut request = [0; 1024];
                assert!(connection.read(&mut request).unwrap() > 0);
                write!(connection, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-3/100\r\nContent-Length: 4\r\nConnection: close\r\n\r\nGRIB").unwrap();
            }
        });
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let http = proxy_client();
        let error = runtime.block_on(fetch_capped(&http, &url, 1024)).unwrap_err();
        assert!(error.to_string().contains("incomplete object"));
        let reply = proxy_error_reply(&error, "502 Bad Gateway");
        assert_eq!(reply.status, "502 Bad Gateway");
        assert!(reply.headers.contains(&("Cache-Control", "no-store".to_owned())));
        let (_, body, range) = runtime.block_on(fetch_capped_range(&http, &url, "bytes=0-3")).unwrap();
        assert_eq!(body, b"GRIB");
        assert_eq!(range, "bytes 0-3/100");
        upstream.join().unwrap();
    }

    #[test]
    fn the_token_check_is_exact_and_length_safe() {
        assert!(constant_time_eq("hunter2", "hunter2"));
        assert!(!constant_time_eq("hunter2", "hunter3"));
        assert!(!constant_time_eq("hunter2", "hunter22"));
        assert!(!constant_time_eq("", "x"));
        // An empty configured token means the server is open; that decision is made before this
        // is ever called, but two empties must not compare unequal.
        assert!(constant_time_eq("", ""));
        // A dashboard's `?token=` form.
        assert_eq!(query_token("site=KTLX&token=abc"), Some("abc".to_string()));
        assert_eq!(query_token("site=KTLX"), None);
    }

    #[test]
    fn versioned_product_catalog_has_stable_ids_and_units() {
        let catalog: serde_json::Value = serde_json::from_slice(&products_json()).unwrap();
        assert_eq!(catalog["api_version"], 1);
        assert!(catalog["radar_sites"]
            .as_array()
            .unwrap()
            .iter()
            .any(|site| site["id"] == "KTLX"));
        assert!(catalog["radar_products"]
            .as_array()
            .unwrap()
            .iter()
            .any(|product| product["id"] == "REF" && product["units"] == "dBZ"));
        assert!(catalog["mrms_products"]
            .as_array()
            .unwrap()
            .iter()
            .any(|product| product["id"] == "mrms.composite-reflectivity"));
    }

    #[test]
    fn loop_selection_uses_exact_archive_times_before_requested_end() {
        let objects = [0, 5, 10, 15]
            .into_iter()
            .map(|minute| {
                wxdata::level2::Identifier::new(format!(
                    "KTLX20240526_01{minute:02}00_V06"
                ))
            })
            .collect::<Vec<_>>();
        let end = "2024-05-26T01:12:00Z".parse().unwrap();
        let times = select_loop_times(&objects, end, 2);
        assert_eq!(
            times
                .iter()
                .map(|time| time.format("%H:%M").to_string())
                .collect::<Vec<_>>(),
            ["01:05", "01:10"]
        );
    }

    #[test]
    fn loop_timing_can_follow_source_intervals() {
        let times = ["01:00", "01:05", "01:12"]
            .map(|time| format!("2024-05-26T{time}:00Z").parse().unwrap());
        assert_eq!(loop_delays(&times, 2, false), [500, 500, 500]);
        assert_eq!(loop_delays(&times, 2, true), [300_000, 420_000, 420_000]);
    }

    #[test]
    fn a_palette_is_an_exact_builtin_name_or_a_refusal() {
        let rain = Frame::parse("site=KTLX&palette=Ben%27s%20BR").unwrap();
        assert_eq!(rain.palette.as_deref(), Some("Ben's BR"));
        let wind = Frame::parse("site=KTLX&product=VEL&palette=SamBV").unwrap();
        assert_eq!(wind.palette.as_deref(), Some("SamBV"));
        let cc = Frame::parse("site=KTLX&product=CC&palette=Stony%20Brook%20University").unwrap();
        let zdr = Frame::parse("site=KTLX&product=ZDR&palette=Stony%20Brook%20University").unwrap();
        assert_ne!(cc.tag(), zdr.tag());
        assert!(Frame::parse("site=KTLX&product=CC&palette=NWS%20St.%20Louis%20CC").is_ok());
        assert!(Frame::parse("site=KTLX&product=CC&palette=Russian%20CC").is_ok());
        assert!(Frame::parse("site=KTLX&product=ZDR&palette=WDT%20CU%20ZDR").is_ok());
        assert!(Frame::parse("site=KTLX&product=ZDR&palette=Classic%20ZDR").is_ok());
        assert!(Frame::parse("site=KTLX&product=ZDR&palette=Russian%20CC").is_err());
        assert!(Frame::parse("site=KTLX&palette=SamBV").is_err());
        let classic = Frame::parse("site=KTLX&palette=Classic%20GRLevelX").unwrap();
        assert_eq!(classic.palette.as_deref(), Some("Classic GRLevelX"));
        assert!(Frame::parse("site=KTLX&product=VEL&palette=Classic%20GRLevelX").is_err());
        let name = crate::colormap::alt_names(wxdata::level2::Moment::Reflectivity)
            .next()
            .expect("reflectivity has an alternate");
        let q = format!("site=KTLX&palette={}", crate::cloud::urlencode(name));
        let f = Frame::parse(&q).unwrap();
        assert_eq!(f.palette.as_deref(), Some(name));
        // The palette changes the pixels, so it has to change the filename too.
        assert_ne!(f.tag(), Frame::parse("site=KTLX").unwrap().tag());
        assert!(
            !f.tag().contains(['/', '\\', ' ']),
            "tag becomes a filename"
        );

        // Not a name of a table this product has, not a path, not a near miss.
        assert!(Frame::parse("site=KTLX&palette=viridis").is_err());
        assert!(Frame::parse("site=KTLX&palette=../../etc/passwd").is_err());
        // The alternate belongs to reflectivity; spectrum width has none at all.
        assert!(Frame::parse(&format!("site=KTLX&product=SW&palette={name}")).is_err());
    }

    #[test]
    fn a_frame_carries_everything_that_changes_the_pixels() {
        let f = Frame::parse("site=KOUN&product=vel&size=512&zoom=8&tilt=2&basemap=light").unwrap();
        assert_eq!(f.site, "KOUN");
        assert_eq!(f.px, 512);
        assert_eq!(f.tilt, 2);
        // Two renders that differ in any knob must not share a cache key or a filename.
        let other =
            Frame::parse("site=KOUN&product=vel&size=512&zoom=8&tilt=3&basemap=light").unwrap();
        assert_ne!(f.tag(), other.tag());
        assert!(
            !f.tag().contains(['/', '\\', ' ']),
            "tag becomes a filename"
        );

        // Defaults are the dashboard case: latest reflectivity on the dark vector map.
        let d = Frame::parse("").unwrap();
        assert_eq!(d.site, "KTLX");
        assert_eq!(d.zoom_tag, "auto");

        // A site is pasted into a URL by whoever is looking; it also becomes a path segment.
        assert!(Frame::parse("site=../../etc").is_err());
        assert!(Frame::parse("product=NOPE").is_err());
    }

    #[test]
    fn the_dashboard_points_at_the_radar_nearest_home() {
        let mut server = Server {
            token: String::new(),
            public: false,
            spots: vec![Spot {
                marker_id: None,
                name: "home".to_string(),
                lat: 35.22,
                lon: -97.44,
                radius_mi: 20.0,
                home: true,
            }],
            web_root: None,
            rt: tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap(),
            http: reqwest::Client::new(),
            proxy_http: proxy_client(),
            cache: Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(ANSWER_CACHE).unwrap(),
            )),
            proxy_cache: Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(PROXY_CACHE_ENTRIES).unwrap(),
            )),
            render: Mutex::new(()),
            status_refresh: StatusCache::default(),
        };
        let page = index(&server);
        assert!(page.contains("KTLX"), "Norman's nearest radar is KTLX");
        // The page is the only thing served at `/` without a web root, so it has to carry its own
        // refresh — a wall display nobody touches is the whole point.
        assert!(page.contains("setInterval"));
        // Spot names reach the page as `textContent`, never pasted into HTML.
        assert!(page.contains("name.textContent = s.name"));
        server.spots[0].lon = 151.21;
        server.spots[0].lat = -33.87;
        let page = index(&server);
        assert!(page.contains(r#"id="site"></span>"#));
        assert!(!page.contains("KTLX"));
        assert!(!page.contains("/cells.json?site="));
    }

    #[test]
    fn unknown_paths_404() {
        // A server with no spots: routing is independent of what it would report.
        let server = Server {
            token: String::new(),
            public: false,
            spots: Vec::new(),
            web_root: None,
            rt: tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap(),
            http: reqwest::Client::new(),
            proxy_http: proxy_client(),
            cache: Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(ANSWER_CACHE).unwrap(),
            )),
            proxy_cache: Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(PROXY_CACHE_ENTRIES).unwrap(),
            )),
            render: Mutex::new(()),
            status_refresh: StatusCache::default(),
        };
        let Reply {
            status,
            ctype,
            body,
            ..
        } = route(&server, "/etc/passwd", "", None, None);
        assert_eq!(status, "404 Not Found");
        assert_eq!(ctype, "application/json");
        assert!(String::from_utf8_lossy(&body).contains("no such endpoint"));

        let status = route(&server, "/", "", None, None).status;
        assert_eq!(status, "200 OK");
    }

    #[test]
    fn static_serving_refuses_to_walk_out_of_the_web_root() {
        let server = Server {
            token: String::new(),
            public: false,
            spots: Vec::new(),
            web_root: Some(std::path::PathBuf::from("/var/empty")),
            rt: tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap(),
            http: reqwest::Client::new(),
            proxy_http: proxy_client(),
            cache: Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(ANSWER_CACHE).unwrap(),
            )),
            proxy_cache: Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(PROXY_CACHE_ENTRIES).unwrap(),
            )),
            render: Mutex::new(()),
            status_refresh: StatusCache::default(),
        };
        for path in [
            "/../../etc/passwd",
            "/dist/../../../etc/shadow",
            "/..%2f..%2fetc/passwd",
            "//etc/passwd",
        ] {
            let status = route(&server, path, "", None, None).status;
            assert_eq!(status, "404 Not Found", "{path} must not be served");
        }
        assert_eq!(
            content_type(std::path::Path::new("a/b.wasm")),
            "application/wasm"
        );
        // A manifest served as octet-stream is a manifest the browser ignores, and the app then
        // silently stops being installable.
        assert_eq!(
            content_type(std::path::Path::new("manifest.webmanifest")),
            "application/manifest+json"
        );
    }

    /// The TTL a proxied response gets here must be the one the edge worker gives it. These are
    /// the values in `cacheSeconds` (web/_worker.js/proxy-core.js) written out — if that table
    /// moves, this fails and says so, instead of two deployments quietly disagreeing about how
    /// long a volume is good for.
    /// `--web-root web` has to be able to serve `/lite/`, which is a directory. Reading one is an
    /// error, and that error read as a 404 — the lite viewer was simply unreachable this way.
    #[test]
    fn a_directory_is_served_as_its_index() {
        let dir = std::env::temp_dir().join(format!("hookecho-serve-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("lite")).unwrap();
        std::fs::write(dir.join("lite/index.html"), b"<!doctype html>lite").unwrap();
        let server = Server {
            token: String::new(),
            public: false,
            spots: Vec::new(),
            web_root: Some(dir.clone()),
            rt: tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap(),
            http: reqwest::Client::new(),
            proxy_http: proxy_client(),
            cache: Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(ANSWER_CACHE).unwrap(),
            )),
            proxy_cache: Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(PROXY_CACHE_ENTRIES).unwrap(),
            )),
            render: Mutex::new(()),
            status_refresh: StatusCache::default(),
        };
        let body = route(&server, "/lite/", "", None, None).body;
        assert_eq!(String::from_utf8_lossy(&body), "<!doctype html>lite");
        // Still no way out of the root, trailing slash or not.
        assert_eq!(route(&server, "/../", "", None, None).status, "404 Not Found");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn cache_ttls_match_the_edge_worker() {
        assert_eq!(cache_seconds(ARCHIVE_BUCKET, "", ""), 3600);
        assert_eq!(cache_seconds(ARCHIVE_BUCKET, "list-type=2", ""), 15);
        assert_eq!(cache_seconds("maps.dwd.de", "LAYERS=rv&TIME=2026", ""), 300);
        assert_eq!(cache_seconds("maps.dwd.de", "LAYERS=rv", ""), 15);
        assert_eq!(cache_seconds("geo.weather.gc.ca", "SERVICE=WFS", ""), 15);
        assert_eq!(cache_seconds("api.weather.gov", "", ""), 15);
        assert_eq!(cache_seconds("opendata.dwd.de", "", ""), 15);
        assert_eq!(cache_seconds("mesonet-nexrad.agron.iastate.edu", "", ""), 15);
        assert_eq!(cache_seconds("tgftp.nws.noaa.gov", "", ""), 300);
        assert_eq!(cache_seconds("tgftp.nws.noaa.gov", "", "SL.us008001/DF.of/DC.radar/DS.p59hi/SI.ktlx/sn.last"), 15);
        assert_eq!(cache_seconds("tgftp.nws.noaa.gov", "", "SL.us008001/DF.of/DC.radar/DS.p59hi/SI.ktlx/sn.0001"), 300);
        assert_eq!(cache_seconds("cwwp2.dot.ca.gov", "", ""), 60);
        assert!(ALLOWED_HOSTS.contains(&"its.txdot.gov"));
        assert_eq!(cache_seconds("its.txdot.gov", "", ""), 60);
        assert_eq!(cache_seconds("www.spotternetwork.org", "", ""), 60);
        assert_eq!(cache_seconds("basemaps.cartocdn.com", "", ""), 300);
    }

    #[test]
    fn daytime_goes_files_have_a_bounded_larger_proxy_limit() {
        for host in ["noaa-goes19.s3.amazonaws.com", "noaa-goes18.s3.amazonaws.com", "noaa-goes16.s3.amazonaws.com"] {
            assert!(ALLOWED_HOSTS.contains(&host));
            assert_eq!(proxy_max_bytes(host), 96 * 1024 * 1024);
        }
        assert_eq!(proxy_max_bytes("noaa-gfs-bdp-pds.s3.amazonaws.com"), PROXY_MAX_BYTES);
    }

    #[test]
    fn model_ranges_are_bounded_and_host_scoped() {
        assert!(valid_model_range("noaa-rrfs-ops-pds.s3.amazonaws.com", "bytes=1234-4567"));
        assert!(!model_range_host("unidata-nexrad-level3.s3.amazonaws.com"));
        assert!(valid_model_range("noaa-gfs-bdp-pds.s3.amazonaws.com", "bytes=0-1023"));
        assert!(valid_model_range("nomads.ncep.noaa.gov", "bytes=1024-"));
        assert!(!valid_model_range("api.weather.gov", "bytes=0-1023"));
        assert!(!valid_model_range("noaa-gfs-bdp-pds.s3.amazonaws.com", "bytes=4-1"));
        assert!(!valid_model_range("noaa-gfs-bdp-pds.s3.amazonaws.com", "bytes=0-67108864"));
        assert!(!valid_model_range("noaa-gfs-bdp-pds.s3.amazonaws.com", "bytes=0-abc"));
    }

    /// The byte bound is what stops a handful of archive volumes from being the whole heap. It has
    /// to evict on total size, not only on entry count — 64 volumes is 64 × tens of MB.
    #[test]
    fn the_proxy_cache_evicts_on_bytes_not_just_entries() {
        let mut cache =
            lru::LruCache::new(std::num::NonZeroUsize::new(PROXY_CACHE_ENTRIES).unwrap());
        let held = |c: &lru::LruCache<String, ProxyHit>| {
            c.iter().map(|(_, h)| h.body.len()).sum::<usize>()
        };
        // Ten entries of 64 MB: well inside the entry cap, well past the byte cap.
        for i in 0..10 {
            cache.put(
                format!("https://example.invalid/{i}"),
                ProxyHit {
                    at: Instant::now(),
                    upstream_age: 0,
                    ctype: "application/octet-stream",
                    body: std::sync::Arc::new(vec![0u8; 64 * 1024 * 1024]),
                    etag: String::new(),
                },
            );
            while held(&cache) > PROXY_CACHE_BYTES && cache.len() > 1 {
                cache.pop_lru();
            }
        }
        assert!(held(&cache) <= PROXY_CACHE_BYTES, "byte bound not honoured");
        assert!(cache.len() < 10, "nothing was evicted");
        // The newest survives — the one a second client is most likely to ask for next.
        assert!(cache.peek("https://example.invalid/9").is_some());
    }

    /// A client already holding the bytes is told so and gets no body; a stale tag gets the body.
    #[test]
    fn a_matching_etag_is_answered_304() {
        let body = std::sync::Arc::new(b"hello".to_vec());
        let etag = etag_of(&body);
        let hit = proxy_reply("text/plain", body.clone(), etag.clone(), 15, 14, Some(&etag));
        assert_eq!(hit.status, "304 Not Modified");
        assert!(hit.body.is_empty());
        assert!(hit
            .headers
            .contains(&("Cache-Control", "public, max-age=15".to_string())));
        assert!(hit.headers.contains(&("Age", "14".to_string())));
        let miss = proxy_reply("text/plain", body, etag, 15, 14, Some("\"stale\""));
        assert_eq!(miss.status, "200 OK");
        assert_eq!(miss.body, b"hello");
        assert!(miss.headers.contains(&("Age", "14".to_string())));
        // Different bytes, different tag — an ETag that never moves is worse than none.
        assert_ne!(etag_of(b"hello"), etag_of(b"hellp"));
    }

    #[test]
    fn proxy_freshness_includes_upstream_age_date_and_transfer_time() {
        use reqwest::header::{HeaderMap, HeaderValue, AGE, DATE};
        let now = "2026-11-18T12:00:30Z".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(AGE, HeaderValue::from_static("14"));
        assert_eq!(upstream_cache_age(&headers, now, Duration::from_secs(2)), 16);
        headers.insert(DATE, HeaderValue::from_static("Wed, 18 Nov 2026 12:00:00 GMT"));
        assert_eq!(upstream_cache_age(&headers, now, Duration::from_secs(2)), 30);
        headers.insert(DATE, HeaderValue::from_static("invalid"));
        headers.insert(AGE, HeaderValue::from_static("-4"));
        assert_eq!(upstream_cache_age(&headers, now, Duration::ZERO), 0);
        headers.insert(AGE, HeaderValue::from_static("99999999999999999999999999"));
        assert_eq!(upstream_cache_age(&headers, now, Duration::from_secs(2)), u64::MAX);

        let hit = ProxyHit { at: Instant::now() - Duration::from_secs(2), upstream_age: 14,
            ctype: "text/plain", body: Arc::new(Vec::new()), etag: String::new() };
        assert!(!hit.fresh(15), "upstream age must shorten local freshness");
        assert!(hit.age() >= 16);
        assert!(hit.fresh(3600), "immutable history keeps its longer cache budget");
    }

    #[test]
    fn proxy_refuses_hosts_that_are_not_on_the_list() {
        let server = Server {
            token: String::new(),
            public: false,
            spots: Vec::new(),
            web_root: None,
            rt: tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap(),
            http: reqwest::Client::new(),
            proxy_http: proxy_client(),
            cache: Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(ANSWER_CACHE).unwrap(),
            )),
            proxy_cache: Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(PROXY_CACHE_ENTRIES).unwrap(),
            )),
            render: Mutex::new(()),
            status_refresh: StatusCache::default(),
        };
        for path in [
            "/proxy/evil.example.com/x",
            // Suffix and prefix games against a host that *is* allowed: match is exact.
            "/proxy/api.weather.gov.evil.example.com/alerts",
            "/proxy/evil.example.com#api.weather.gov/alerts",
            "/proxy/api.weather.gov",
        ] {
            let status = route(&server, path, "", None, None).status;
            assert_eq!(status, "403 Forbidden", "{path} must not be proxied");
        }
    }

    #[test]
    fn opera_only_proxies_hourly_indexes_and_odim_objects() {
        let host = "s3.r1.cloud.eumetsat.int";
        assert!(ALLOWED_HOSTS.contains(&host));
        assert!(proxy_max_bytes(host) >= 48 * 1024 * 1024);
        let listing = "list-type=2&prefix=2026/12/13/NL/nldhl/PVOL/nldhl@20261213T03";
        assert!(opera_request("openradar-24h", listing));
        assert!(opera_request("openradar-24h", "list-type=2&prefix=2026/12/13/OPERA/COMP/OPERA@20261213T03"));
        for key in [
            "NL/nldhl/PVOL/nldhl@20261213T0300@0.3_0.8@DBZH_VRADH.h5",
            "NL/nlhrw/PVOL/nlhrw@20261213T0300@0.3@DBZH.h5",
            "SE/seang/SCAN/seang@20261213T0330@-0.5@DBZH_TH_VRADH.h5",
            "IS/isx2/PVOL/isx2@20261213T0330@0.5@DBZH.h5",
            "OPERA/COMP/OPERA@20261213T0315@0@DBZH.h5",
        ] {
            let path = format!("openradar-24h/2026/12/13/{key}");
            assert!(opera_request(&path, ""), "{key}");
            assert!(!opera_request(&path, "versionId=other"));
        }
        assert!(!opera_request("other", listing));
        assert!(!opera_request("openradar-24h", "list-type=2"));
        assert!(!opera_request("openradar-24h", &format!("{listing}&prefix=other")));
        assert!(!opera_request("openradar-24h/2026/12/13/OPERA/COMP/OPERA@20261213T0315@0@RATE.h5", ""));
        assert!(!opera_request("openradar-24h/2026/12/13/NL/nldhl/PVOL/nlhrw@20261213T0300@0.3@DBZH.h5", ""));
    }

    #[test]
    fn label_values_cannot_forge_metric_lines() {
        assert_eq!(escape_label("Home"), "Home");
        assert_eq!(
            escape_label("a\"} 1\nhookecho_spot_alerts{spot=\"b"),
            "a\\\"} 1\\nhookecho_spot_alerts{spot=\\\"b"
        );
        // Backslash first, or the escapes below it get escaped twice.
        assert_eq!(escape_label(r#"c:\tmp"#), r"c:\\tmp");
    }

    #[test]
    fn requests_are_counted_by_route() {
        let server = Server {
            token: String::new(),
            public: false,
            spots: Vec::new(),
            web_root: None,
            rt: tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap(),
            http: reqwest::Client::new(),
            proxy_http: proxy_client(),
            cache: Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(ANSWER_CACHE).unwrap(),
            )),
            proxy_cache: Mutex::new(lru::LruCache::new(
                std::num::NonZeroUsize::new(PROXY_CACHE_ENTRIES).unwrap(),
            )),
            render: Mutex::new(()),
            status_refresh: StatusCache::default(),
        };
        let i = ROUTES.iter().position(|r| *r == "index").unwrap();
        let before = REQUESTS[i].load(Ordering::Relaxed);
        route(&server, "/", "", None, None);
        // Counters are process-wide and the test threads share them, so this asserts movement
        // rather than an exact delta — another test routing "/" must not fail this one.
        assert!(REQUESTS[i].load(Ordering::Relaxed) > before);
    }
}

#[cfg(test)]
mod cache_hygiene_tests {
    use super::*;

    /// A render is reusable for its whole TTL, and the answer says so — without this header a CDN
    /// in front of the server treats every view as a fresh origin request.
    #[test]
    fn image_answers_are_cacheable() {
        let reply = image_reply("image/png", vec![1, 2, 3]);
        assert_eq!(reply.status, "200 OK");
        assert!(reply
            .headers
            .contains(&("Cache-Control", "public, max-age=300".to_string())));
    }

    /// A file just written is reused; one backdated past the TTL is not; a missing one is absent.
    #[test]
    fn only_young_files_are_reused() {
        let dir = std::env::temp_dir().join(format!("hookecho-fresh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("snapshot.png");

        assert!(fresh_on_disk(&path).is_none(), "no file is no answer");
        std::fs::write(&path, b"pixels").unwrap();
        assert_eq!(fresh_on_disk(&path).as_deref(), Some(&b"pixels"[..]));

        // An empty file is what a half-finished render leaves behind, and it is not an answer.
        std::fs::write(&path, b"").unwrap();
        assert!(fresh_on_disk(&path).is_none());

        // Backdated past the TTL: the volume has moved on, so the pixels have to be rebuilt.
        std::fs::write(&path, b"pixels").unwrap();
        let old = std::time::SystemTime::now() - SNAPSHOT_TTL - Duration::from_secs(1);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert!(fresh_on_disk(&path).is_none(), "stale file was reused");

        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod preset_gate_tests {
    use super::*;

    /// The frames the site embeds are served without a token; everything else is not. This is the
    /// whole public surface of the origin, so it is worth spelling out.
    #[test]
    fn only_the_site_frames_are_public() {
        // Allowed: a known radar's default frame, with or without the page's cache-buster.
        assert!(is_preset("/snapshot.png", "site=KTLX"));
        assert!(is_preset("/snapshot.png", "site=KTLX&t=123"));
        assert!(is_preset("/snapshot.png", "site=TOKC")); // TDWR — a still, not a loop
        assert!(is_preset("/loop.gif", "site=KTLX"));
        assert!(is_preset("/loop.mp4", "site=KTLX"));
        assert!(is_preset("/snapshot.png", "site=KTLX&product=VEL"));
        assert!(is_preset("/loop.mp4", "product=VEL&site=KTLX"));
        assert!(is_preset("/national.png", ""));
        assert!(is_preset("/national.png", "t=99"));
        assert!(is_preset("/national.mp4", ""));
        assert!(is_preset("/health.json", ""));

        // Refused: any other knob, however harmless it looks.
        assert!(!is_preset("/snapshot.png", "site=KTLX&size=2048"));
        assert!(!is_preset("/snapshot.png", "site=KTLX&product=CC"));
        assert!(!is_preset("/snapshot.png", "product=VEL"));
        assert!(!is_preset("/snapshot.png", "site=KTLX&zoom=12"));
        assert!(!is_preset("/snapshot.png", "site=KTLX&basemap=satellite"));
        assert!(!is_preset("/loop.gif", "site=KTLX&frames=12"));
        assert!(!is_preset("/national.png", "size=2048"));
        assert!(!is_preset("/national.mp4", "frames=30"));

        // Refused: a site nobody has heard of, and a loop of a radar with no archive to step.
        assert!(!is_preset("/snapshot.png", "site=ZZZZ"));
        assert!(!is_preset("/loop.gif", "site=TOKC"));
        assert!(!is_preset("/loop.mp4", "site=TOKC"));
        assert!(!is_preset("/snapshot.png", ""));

        // Refused: everything that is not an image the site embeds.
        assert!(!is_preset("/status.json", ""));
        assert!(!is_preset("/metrics", ""));
        assert!(!is_preset("/proxy/https://example.invalid/x", ""));
        assert!(!is_preset("/", ""));
    }
}
