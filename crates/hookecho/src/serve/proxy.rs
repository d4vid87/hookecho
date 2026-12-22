//! Allowlisted upstream requests, response validation and bounded caching.

use super::{Reply, Server};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How many proxied responses are kept, and how many bytes they may take between them. An archive
/// volume is a few MB, so the byte bound is what actually binds; the entry count stops a run of
/// tiny tiles from holding a long tail.
pub(super) const PROXY_CACHE_ENTRIES: usize = 64;
const PROXY_CACHE_BYTES: usize = 256 * 1024 * 1024;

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
    "noaa-gefs-pds.s3.amazonaws.com",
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
    // A cached WWA page can miss a new CAP id even after NOAA publishes the boundary.
    if host == "mapservices.weather.noaa.gov" && path.contains("/WWA/watch_warn_adv/MapServer/") {
        return 30;
    }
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
pub(super) struct ProxyHit {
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

pub(super) fn proxy_client() -> reqwest::Client {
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

pub(super) fn regional_radar_bad_method(method: &str, path: &str) -> bool {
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
pub(super) fn regional_radar(server: &Server, path: &str, query: &str, if_none_match: Option<&str>) -> Reply {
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
pub(super) fn proxy(server: &Server, path: &str, query: &str, if_none_match: Option<&str>, range: Option<&str>) -> Reply {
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
        "noaa-gefs-pds.s3.amazonaws.com",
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

pub(super) struct CacheStats {
    pub(super) hits: u64,
    pub(super) misses: u64,
    pub(super) entries: usize,
    pub(super) bytes: usize,
}

pub(super) fn cache_stats(server: &Server) -> CacheStats {
    let cache = server.proxy_cache.lock().unwrap();
    CacheStats {
        hits: PROXY_HITS.load(Ordering::Relaxed),
        misses: PROXY_MISSES.load(Ordering::Relaxed),
        entries: cache.len(),
        bytes: cache.iter().map(|(_, hit)| hit.body.len()).sum(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{route, test_server};
    use std::net::TcpListener;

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

    /// The TTL a proxied response gets here must be the one the edge worker gives it. These are
    /// the values in `cacheSeconds` (web/_worker.js/proxy-core.js) written out — if that table
    /// moves, this fails and says so, instead of two deployments quietly disagreeing about how
    /// long a volume is good for.
    #[test]
    fn cache_ttls_match_the_edge_worker() {
        assert_eq!(cache_seconds(ARCHIVE_BUCKET, "", ""), 3600);
        assert_eq!(cache_seconds(ARCHIVE_BUCKET, "list-type=2", ""), 15);
        assert_eq!(cache_seconds("maps.dwd.de", "LAYERS=rv&TIME=2026", ""), 300);
        assert_eq!(cache_seconds("maps.dwd.de", "LAYERS=rv", ""), 15);
        assert_eq!(cache_seconds("geo.weather.gc.ca", "SERVICE=WFS", ""), 15);
        assert_eq!(cache_seconds("api.weather.gov", "", ""), 15);
        assert_eq!(cache_seconds("mapservices.weather.noaa.gov", "", "eventdriven/rest/services/WWA/watch_warn_adv/MapServer/1/query"), 30);
        assert_eq!(cache_seconds("mapservices.weather.noaa.gov", "", "tropical/"), 300);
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
        assert!(ALLOWED_HOSTS.contains(&"noaa-gefs-pds.s3.amazonaws.com"));
        assert!(valid_model_range("noaa-gefs-pds.s3.amazonaws.com", "bytes=4064801-4795648"));
        assert!(!valid_model_range("noaa-gefs-pds.s3.amazonaws.com", "bytes=0-67108864"));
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
        let server = test_server();
        for path in [
            "/proxy/evil.example.com/x",
            // Suffix and prefix games against a host that *is* allowed: match is exact.
            "/proxy/api.weather.gov.evil.example.com/alerts",
            "/proxy/evil.example.com#api.weather.gov/alerts",
            "/proxy/api.weather.gov",
        ] {
            let status = route(&server, path, "", None, None, false).status;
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
}
