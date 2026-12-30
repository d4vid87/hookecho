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

mod api;
mod dashboard;
mod images;
mod metrics;
mod proxy;
mod status_cache;

use api::{cells_json, frame_json, health_json, probe_json, products_json};
use dashboard::index;
use images::{loop_clip, national, national_clip, snapshot};
use metrics::{count, metrics};
use proxy::{
    PROXY_CACHE_ENTRIES, ProxyHit, proxy, proxy_client, regional_radar, regional_radar_bad_method,
};
use status_cache::{StatusCache, cached_json};

use crate::status::Spot;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a JSON answer is reused before the feeds are asked again.
const JSON_TTL: Duration = Duration::from_secs(60);

/// How many built answers are kept. The snapshot key carries `px` and `zoom`, which the client
/// picks, so this cannot be a map that only grows — a poller walking zoom levels would otherwise
/// pin every render it ever asked for.
const ANSWER_CACHE: usize = 64;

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
    director: Mutex<Option<crate::director::Director>>,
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
        director: Mutex::default(),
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
    fn broadcast_requires_a_local_radar_navigation() {
        let mut headers = [
            "Sec-Fetch-Mode: navigate",
            "Sec-Fetch-Dest: document",
            "Sec-Fetch-User: ?1",
            "Sec-Fetch-Site: same-origin",
        ].map(str::to_string);
        assert_eq!(broadcast_navigation(&headers), Some(Launch::Direct));
        for i in 0..headers.len() {
            let removed = std::mem::take(&mut headers[i]);
            assert_eq!(broadcast_navigation(&headers), None);
            headers[i] = removed;
        }
        headers[1] = "Sec-Fetch-Dest: empty".into();
        headers[2].clear();
        assert_eq!(broadcast_navigation(&headers), Some(Launch::Embedded));
        headers[0] = "Sec-Fetch-Mode: cors".into();
        assert_eq!(broadcast_navigation(&headers), None);
        headers[0] = "Sec-Fetch-Mode: navigate".into();
        headers[3] = "Sec-Fetch-Site: same-site".into();
        assert_eq!(broadcast_navigation(&headers), None);
    }

    #[test]
    fn broadcast_forwarded_popup_opens_only_its_own_desk() {
        let origin = "http://127.0.0.1:4399/";
        let server = Server {
            rt: tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap(),
            ..test_server()
        };
        let page = broadcast_redirect(&server, Launch::Embedded, origin);
        let direct = broadcast_redirect(&server, Launch::Direct, origin);
        assert_eq!(page.status, "200 OK");
        assert_eq!(direct.status, "303 See Other");
        let url = &direct.headers.iter().find(|(k, _)| *k == "Location").unwrap().1;
        assert!(String::from_utf8(page.body).unwrap().contains(&format!("location.replace(\"{url}\")")));
        server.rt.block_on(async {
            let client = reqwest::Client::builder().no_proxy().build().unwrap();
            let request = |path: &str, source: &str, dest: &str| {
                client.get(format!("{url}{path}")).header("Sec-Fetch-Site", "same-site")
                    .header("Sec-Fetch-Mode", "navigate").header("Sec-Fetch-Dest", dest)
                    .header("Referer", source)
            };
            assert_eq!(request("", origin, "empty").send().await.unwrap().status(), 200);
            assert_eq!(request("", "http://127.0.0.1:4398/", "empty").send().await.unwrap().status(), 403);
            assert_eq!(request("", origin, "iframe").send().await.unwrap().status(), 403);
            for path in ["?scene=other", "frame", "program", "sites", "arm", "publish"] {
                assert_eq!(request(path, origin, "empty").send().await.unwrap().status(), 403);
            }
        });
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

#[derive(Debug, PartialEq)]
enum Launch { Direct, Embedded }

// Only a same-origin navigation from the local radar may start the desk.
// Static hosts and LAN visitors get the desktop connection instructions instead.
fn broadcast_navigation(headers: &[String]) -> Option<Launch> {
    let has = |name: &str, value: &str| headers.iter().any(|h|
        h.split_once(':').is_some_and(|(k, v)| k.eq_ignore_ascii_case(name) && v.trim() == value)
    );
    if !has("sec-fetch-mode", "navigate") || !has("sec-fetch-site", "same-origin") {
        return None;
    }
    if has("sec-fetch-dest", "document") && has("sec-fetch-user", "?1") {
        Some(Launch::Direct)
    } else if has("sec-fetch-dest", "empty") {
        // Embedded browsers can forward a popup through a service worker
        // without Sec-Fetch-User. A normal fetch cannot set mode=navigate.
        Some(Launch::Embedded)
    } else {
        None
    }
}

fn broadcast_redirect(server: &Server, launch: Launch, origin: &str) -> Reply {
    let mut slot = server.director.lock().unwrap_or_else(|e| e.into_inner());
    match crate::director::Director::ensure_for(&mut slot, server.rt.handle(), Some(origin)) {
        // A forwarded navigation cannot follow a cross-origin 303. Commit a
        // local document first, sending only its origin to the disarmed desk.
        Ok(port) if launch == Launch::Embedded => Reply {
            status: "200 OK",
            ctype: "text/html; charset=utf-8",
            headers: vec![
                ("Cache-Control", "no-store".into()),
                ("Referrer-Policy", "origin".into()),
                ("X-Frame-Options", "DENY".into()),
            ],
            body: format!(r#"<!doctype html><meta name="color-scheme" content="dark">
<title>Opening Broadcast · HookEcho</title>
<script>location.replace("http://127.0.0.1:{port}/")</script>
<a href="http://127.0.0.1:{port}/">Open Broadcast</a>"#).into_bytes(),
        },
        Ok(port) => Reply {
            status: "303 See Other",
            ctype: "text/plain",
            headers: vec![
                ("Location", format!("http://127.0.0.1:{port}/")),
                ("Cache-Control", "no-store".into()),
                ("Referrer-Policy", "no-referrer".into()),
            ],
            body: Vec::new(),
        },
        Err(error) => {
            log::warn!("Broadcast Mode launch failed: {error}");
            static_file(server, "/broadcast/", false)
        }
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
    let mut brotli = false;
    {
        let supplied = query_token(query);
        for h in &headers {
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
            } else if name.eq_ignore_ascii_case("accept-encoding") {
                brotli |= accepts_brotli(value);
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
    let launch = if authorized && method == "GET" && path == "/broadcast/"
        && server.web_root.is_some() && stream.peer_addr()?.ip().is_loopback()
        && stream.local_addr()?.ip().is_loopback()
    {
        broadcast_navigation(&headers)
    } else {
        None
    };
    let reply = if regional_radar_bad_method(method, path) {
        ("405 Method Not Allowed", "application/json", br#"{"error":"GET required"}"#.to_vec()).into()
    } else if let Some(launch) = launch {
        let addr = stream.local_addr()?;
        let localhost = format!("localhost:{}", addr.port());
        let host = headers.iter().filter_map(|h| h.split_once(':'))
            .find(|(key, _)| key.eq_ignore_ascii_case("host")).map(|(_, val)| val.trim());
        let origin = if host == Some(&localhost) {
            format!("http://{localhost}/")
        } else {
            format!("http://{addr}/")
        };
        broadcast_redirect(server, launch, &origin)
    } else if authorized {
        route(server, path, query, if_none_match.as_deref(), range.as_deref(), brotli && method == "GET")
    } else if server.public {
        // The public hostname serves the fixed frames the site embeds and nothing else. Anything
        // else — another size, another product, a status page — needs the token, which is how the
        // owner keeps the full parameter surface without handing it to the internet.
        if is_preset(path, query) {
            route(server, path, query, if_none_match.as_deref(), range.as_deref(), false)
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
            format!("public, max-age={}", images::SNAPSHOT_TTL.as_secs()),
        )],
    }
}

fn route(
    server: &Server, path: &str, query: &str,
    if_none_match: Option<&str>, range: Option<&str>, brotli: bool,
) -> Reply {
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
        "/" if server.web_root.is_some() => static_file(server, "/index.html", false),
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
        _ if server.web_root.is_some() => static_file(server, path, brotli && range.is_none()),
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
fn static_file(server: &Server, path: &str, brotli: bool) -> Reply {
    let Some(root) = &server.web_root else {
        return not_found().into();
    };
    let rel = path.trim_start_matches('/');
    if rel.contains("..") || rel.starts_with('/') || rel.contains('\\') {
        log::warn!("refused traversal attempt: {path}");
        return not_found().into();
    }
    // A directory has an index.html or it has nothing — `--web-root web` could not serve /lite/
    // at all before this, because reading a directory is an error and that read as a 404.
    let file = match rel.is_empty() || rel.ends_with('/') {
        true => root.join(rel).join("index.html"),
        false => root.join(rel),
    };
    let versioned = versioned_asset(rel);
    let negotiable = versioned && (rel.ends_with(".wasm") || rel.ends_with(".ttf"));
    // Read just one representation. The original must still exist, so a stale
    // sidecar left by a partial deploy cannot turn a missing asset into a 200.
    let encoded = (negotiable && brotli && file.is_file())
        .then(|| std::fs::read(root.join(format!("{rel}.br"))).ok()).flatten();
    let compressed = encoded.is_some();
    let Some(body) = encoded.or_else(|| std::fs::read(&file).ok()) else {
        return not_found().into();
    };
    let mut reply = Reply::from(("200 OK", content_type(&file), body));
    if negotiable {
        reply.headers.push(("Vary", "Accept-Encoding".into()));
    }
    if compressed {
        reply.headers.push(("Content-Encoding", "br".into()));
    }
    // Workers and the PWA installer request the same bundle as the page.
    // Match the hosted viewer's caching only for versioned build artifacts.
    // Keep authenticated responses and all mutable paths revalidated.
    if server.token.is_empty() && versioned {
        reply.headers.push(("Cache-Control", "private, max-age=31536000, immutable".into()));
    }
    reply
}

// Only opt in on explicit support. A wildcard or br;q=0 keeps the original.
fn accepts_brotli(value: &str) -> bool {
    value.split(',').any(|entry| {
        let mut parts = entry.split(';');
        parts.next().is_some_and(|name| name.trim().eq_ignore_ascii_case("br"))
            && parts.all(|p| p.trim().split_once('=').is_some_and(|(name, weight)| {
                name.trim().eq_ignore_ascii_case("q")
                    && weight.trim().parse::<f32>().is_ok_and(|q| q > 0.0 && q <= 1.0)
            }))
    })
}

fn versioned_asset(rel: &str) -> bool {
    let Some(name) = rel.strip_prefix("dist/").filter(|s| !s.contains('/')) else {
        return false;
    };
    // The radar gallery uses esbuild's eight-character base32 asset hashes.
    if let Some(stem) = name.strip_prefix("radar-preview-").and_then(|s| s.strip_suffix(".webp")) {
        return stem.rsplit_once('-').is_some_and(|(id, hash)| {
            let id = id.strip_suffix("-thumb").unwrap_or(id);
            !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase())
                && hash.len() == 8 && hash.bytes().all(|b| matches!(b, b'A'..=b'Z' | b'2'..=b'7'))
        });
    }
    let Some((stem, "js" | "wasm" | "ttf" | "woff2" | "mp3" | "jpg")) = name.rsplit_once('.') else {
        return false;
    };
    stem.rsplit_once('-').is_some_and(|(prefix, hash)| {
        !prefix.is_empty() && hash.len() == 8 && hash.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// Extension to content type. `application/wasm` is the load-bearing one — browsers refuse to
/// stream-compile a module served as anything else.
fn content_type(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("ttf") => "font/ttf",
        Some("mp3") => "audio/mpeg",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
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

/// When this process started serving, for `/health.json`.
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

#[cfg(test)]
fn test_server() -> Server {
    Server {
        token: String::new(),
        public: false,
        spots: Vec::new(),
        web_root: None,
        director: Mutex::default(),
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_dashboard_points_at_the_radar_nearest_home() {
        let mut server = Server {
            spots: vec![Spot {
                marker_id: None,
                name: "home".to_string(),
                lat: 35.22,
                lon: -97.44,
                radius_mi: 20.0,
                home: true,
            }],
            ..test_server()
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
        let server = test_server();
        let Reply {
            status,
            ctype,
            body,
            ..
        } = route(&server, "/etc/passwd", "", None, None, false);
        assert_eq!(status, "404 Not Found");
        assert_eq!(ctype, "application/json");
        assert!(String::from_utf8_lossy(&body).contains("no such endpoint"));

        let status = route(&server, "/", "", None, None, false).status;
        assert_eq!(status, "200 OK");
    }

    #[test]
    fn static_serving_refuses_to_walk_out_of_the_web_root() {
        let server = Server {
            web_root: Some(std::path::PathBuf::from("/var/empty")),
            ..test_server()
        };
        for path in [
            "/../../etc/passwd",
            "/dist/../../../etc/shadow",
            "/..%2f..%2fetc/passwd",
            "//etc/passwd",
        ] {
            let status = route(&server, path, "", None, None, false).status;
            assert_eq!(status, "404 Not Found", "{path} must not be served");
        }
        assert_eq!(
            content_type(std::path::Path::new("a/b.wasm")),
            "application/wasm"
        );
        assert_eq!(content_type(std::path::Path::new("preview.webp")), "image/webp");
        // A manifest served as octet-stream is a manifest the browser ignores, and the app then
        // silently stops being installable.
        assert_eq!(
            content_type(std::path::Path::new("manifest.webmanifest")),
            "application/manifest+json"
        );
    }

    /// `--web-root web` has to be able to serve `/lite/`, which is a directory. Reading one is an
    /// error, and that error read as a 404 — the lite viewer was simply unreachable this way.
    #[test]
    fn a_directory_is_served_as_its_index() {
        let dir = std::env::temp_dir().join(format!("hookecho-serve-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("lite")).unwrap();
        std::fs::write(dir.join("lite/index.html"), b"<!doctype html>lite").unwrap();
        let server = Server {
            web_root: Some(dir.clone()),
            ..test_server()
        };
        let body = route(&server, "/lite/", "", None, None, false).body;
        assert_eq!(String::from_utf8_lossy(&body), "<!doctype html>lite");
        // Still no way out of the root, trailing slash or not.
        assert_eq!(route(&server, "/../", "", None, None, false).status, "404 Not Found");
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod cache_hygiene_tests {
    use super::*;

    #[test]
    fn compressed_assets_keep_their_type_and_fall_back_to_identity() {
        for header in ["gzip, br", "BR ; q=0.75, zstd", "br"] {
            assert!(accepts_brotli(header));
        }
        for header in ["", "gzip, *", "br;q=0", "br; q=0.000, deflate", "br;q=bad", "brr"] {
            assert!(!accepts_brotli(header));
        }
        let dir = std::env::temp_dir().join(format!("hookecho-encoding-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("dist")).unwrap();
        let server = Server { web_root: Some(dir.clone()), ..test_server() };
        let path = "dist/hookecho_bg-12345678.wasm";
        let sidecar = dir.join(format!("{path}.br"));
        std::fs::write(&sidecar, b"encoded").unwrap();
        assert_eq!(static_file(&server, path, true).status, "404 Not Found");
        std::fs::write(dir.join(path), b"original").unwrap();
        let encoded = static_file(&server, path, true);
        assert_eq!(encoded.ctype, "application/wasm");
        assert_eq!(encoded.body, b"encoded");
        assert!(encoded.headers.contains(&("Content-Encoding", "br".into())));
        assert!(encoded.headers.contains(&("Vary", "Accept-Encoding".into())));
        let plain = static_file(&server, path, false);
        assert_eq!(plain.body, b"original");
        assert!(plain.headers.contains(&("Vary", "Accept-Encoding".into())));
        assert_eq!(route(&server, path, "", None, Some("bytes=0-1"), true).body, b"original");
        std::fs::remove_file(sidecar).unwrap();
        assert_eq!(static_file(&server, path, true).body, b"original");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_hashed_assets_are_immutable_and_only_on_open_servers() {
        for path in [
            "dist/hookecho_bg-a1b2c3d4.wasm", "dist/volume-app-67890abc.js",
            "dist/font-Hack-Regular-12345678.ttf", "dist/radar-preview-watch-5RNEZQOC.webp",
            "dist/radar-preview-watch-thumb-UXYTV52I.webp",
        ] {
            assert!(versioned_asset(path));
        }
        for path in ["dist/preview-UXYTV52I.webp", "dist/radar-preview-watch-lowercas.webp",
                     "sw.js", "dist/lite.js", "dist/bad-0123456z.js", "dist/nested/a-12345678.js",
                     "dist/index-12345678.html", "proxy/tile-12345678.jpg", "dist/short-1234567.js"] {
            assert!(!versioned_asset(path));
        }
        let dir = std::env::temp_dir().join(format!("hookecho-static-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("dist")).unwrap();
        let path = "dist/app-12345678.js";
        let mut server = Server { web_root: Some(dir.clone()), ..test_server() };
        assert!(static_file(&server, path, false).headers.is_empty());
        std::fs::write(dir.join(path), b"script").unwrap();
        assert!(static_file(&server, path, false).headers.iter().any(|(name, value)|
            *name == "Cache-Control" && value.contains("immutable")));
        server.token = "example".into();
        assert!(static_file(&server, path, false).headers.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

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
