// The CORS proxy the browser build needs, host-agnostic.
//
// The wasm build rewrites every feed URL to `{origin}/proxy/{host}/{path}` (crates/wxdata/src/
// net.rs), because NOAA's buckets and the NWS API send no `Access-Control-Allow-Origin`. A static
// host alone therefore serves a demo that draws nothing. This is the same trust boundary the
// native `--serve` proxy enforces (crates/hookecho/src/serve/proxy.rs): the host must be in the
// allowlist exactly, only GET is issued upstream, only validated model byte ranges are forwarded,
// and the response is capped and stripped down to a known content type.
//
// web/_worker.js/index.js (Cloudflare Pages) imports this. It is kept separate from the wiring so
// another host's function can reuse the same allowlist and checks rather than restating them.
//
// The ALLOWED_HOSTS list below is checked against serve/proxy.rs by .github/workflows/demo.yml — the two
// must stay identical, and the deploy fails if they drift.

export const ALLOWED_HOSTS = [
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

export const UPSTREAM_TIMEOUT_MS = 60_000;
export const MAX_BYTES = 64 * 1024 * 1024;
// Daytime GOES C02 CONUS files reach about 70 MB before the browser downsamples them.
const goesMaxBytes = 96 * 1024 * 1024;
const responseLimit = (host) => host.startsWith("noaa-goes") ? goesMaxBytes : MAX_BYTES;

// GRIB messages are read by byte range. Keep this exception limited to the model feeds.
const RANGE_HOSTS = new Set([
  "noaa-gfs-bdp-pds.s3.amazonaws.com",
  "noaa-gefs-pds.s3.amazonaws.com",
  "noaa-hrrr-bdp-pds.s3.amazonaws.com",
  "noaa-rap-pds.s3.amazonaws.com",
  "noaa-nam-pds.s3.amazonaws.com",
  "noaa-nbm-grib2-pds.s3.amazonaws.com",
  "noaa-rrfs-ops-pds.s3.amazonaws.com",
  "nomads.ncep.noaa.gov",
]);

function modelRange(request, host) {
  const value = request.headers.get("range");
  if (!value) return null;
  // A browser may resume a small cached object with Range. Ordinary feeds do not need partial
  // responses: strip that header and fetch the capped whole object, as the local proxy does.
  if (!RANGE_HOSTS.has(host)) return null;
  const match = /^bytes=(\d+)-(\d*)$/.exec(value);
  if (!match) return false;
  const start = Number(match[1]);
  const end = match[2] ? Number(match[2]) : null;
  if (!Number.isSafeInteger(start) || (end !== null &&
      (!Number.isSafeInteger(end) || end < start || end - start + 1 > MAX_BYTES))) return false;
  return value;
}

// Live feeds go stale in seconds; everything else can sit in the CDN cache for five minutes,
// which is what keeps a front-page demo off NOAA's rate limits.
// ponytail: two classes, not a per-host map — add one if a specific feed complains.
export const LIVE_HOSTS = new Set([
  "mesonet-nexrad.agron.iastate.edu", // ONDAS dir.list changes as each volume arrives.
  "unidata-nexrad-level2-chunks.s3.amazonaws.com",
  "api.weather.gov",
  // DWD republishes every `-LATEST-` sweep on a five-minute cycle at a URL that never changes,
  // so the default five-minute TTL can hand out the previous volume for the whole of the next one.
  "opendata.dwd.de",
]);

// Archived Level 2 volumes: the same four volumes are what every visitor on a given radar loads,
// and each is tens of MB, so caching them at the edge is the difference between one S3 fetch per
// hour and one per visitor.
const ARCHIVE_BUCKET = "unidata-nexrad-level2.s3.amazonaws.com";

export const cacheSeconds = (host, search = "", path = "") => {
  // Refresh WWA polygons with the alert retry so new CAP ids can find their boundaries.
  if (host === "mapservices.weather.noaa.gov" && path.includes("/WWA/watch_warn_adv/MapServer/")) return 30;
  if (host === "www.jma.go.jp" || host === "cwaopendata.s3.ap-northeast-1.amazonaws.com") return 60;
  // Caltrans still URLs are stable while the JPEG changes. Keep the proxy's cached copy no older
  // than the open camera card's one-minute refresh interval.
  if (host === "cwwp2.dot.ca.gov" || host === "its.txdot.gov" || host === "www.spotternetwork.org") return 60;
  if (host === "tgftp.nws.noaa.gov" && path.endsWith("/sn.last")) return 15;
  // A bucket listing is how the app finds the newest volume — cache that like a live feed or the
  // loop stops advancing.
  if (search.includes("list-type=")) return 15;
  // A WMS GetMap with no TIME is whatever the layer's default frame happens to be, which turns
  // over every five minutes; one naming a frame is that frame forever. Not in LIVE_HOSTS, because
  // that would put the whole loop — every tile of which names its frame — on a 15-second TTL.
  // The Canadian alerts ride the same rule: a WFS GetFeature carries no TIME and wants the short
  // TTL, since what it returns is the set of alerts in force this minute.
  if (host === "maps.dwd.de" || host === "geo.weather.gc.ca") {
    return search.includes("TIME=") ? 300 : 15;
  }
  // Completed archive objects retain efficient caching; live discovery uses the listing rule.
  if (host === ARCHIVE_BUCKET) return 3600;
  return LIVE_HOSTS.has(host) ? 15 : 300;
};

// The User-Agent the app identifies itself with everywhere else (wxdata::alerts::USER_AGENT);
// api.weather.gov refuses a request without one.
export const USER_AGENT = "hookecho (github.com/d4vid87/hookecho, davidmay87@gmail.com)";

export function contentType(upstream) {
  switch ((upstream.split(";")[0] || "").trim()) {
    case "application/json":
    case "application/geo+json":
      return "application/json";
    case "application/xml":
    case "text/xml":
    case "application/vnd.google-earth.kml+xml":
      return "application/xml";
    case "text/plain":
      return "text/plain; charset=utf-8";
    // HTML is deliberately downgraded: proxied bytes are served from our own origin.
    case "text/html":
      return "text/plain; charset=utf-8";
    case "image/png":
      return "image/png";
    case "image/jpeg":
      return "image/jpeg";
    case "image/webp":
      return "image/webp";
    case "application/x-protobuf":
    case "application/vnd.mapbox-vector-tile":
      return "application/x-protobuf";
    default:
      return "application/octet-stream";
  }
}

// The `etag`/`last-modified` an upstream sent, if any. Passing these through is what makes a
// proxied response revalidatable at all — without them a browser can only refetch whole.
export const validatorsOf = (upstream) => ({
  etag: upstream.headers.get("etag"),
  lastModified: upstream.headers.get("last-modified"),
});

// An ETag is compared weakly: a weak validator is still a correct answer to "is this the same
// bytes I already hold", which is the only question a 304 answers.
const weak = (tag) => tag.trim().replace(/^W\//, "");

/// Whether this request already holds what the upstream just returned.
///
/// The client's conditional headers are read *here* and never forwarded — the upstream call
/// stays a fresh header-free GET, so it keeps hitting the edge cache, and the 304 is ours.
export function notModified(request, { etag, lastModified }) {
  const inm = request.headers.get("if-none-match");
  if (inm) return !!etag && inm.split(",").some((t) => weak(t) === weak(etag));
  const ims = request.headers.get("if-modified-since");
  if (!ims || !lastModified) return false;
  const had = Date.parse(ims);
  const has = Date.parse(lastModified);
  return Number.isFinite(had) && Number.isFinite(has) && has <= had;
}

const refused = (why) =>
  new Response(JSON.stringify({ error: "host not proxyable", why }), {
    status: 403,
    headers: { "content-type": "application/json" },
  });

const badGateway = () =>
  new Response(JSON.stringify({ error: "upstream fetch failed" }), {
    status: 502,
    headers: { "content-type": "application/json", "cache-control": "no-store" },
  });

// Stop a hostile or broken upstream mid-stream rather than after buffering it.
function capped(body, limit) {
  let seen = 0;
  return body.pipeThrough(
    new TransformStream({
      transform(chunk, controller) {
        seen += chunk.byteLength;
        if (seen > limit) throw new Error("response over cap");
        controller.enqueue(chunk);
      },
    }),
  );
}

// This shared S3 host also serves unrelated buckets. Allow only hourly OPERA
// listings and the corresponding ODIM files. Keep in sync with serve/proxy.rs.
function operaRequest(path, search) {
  const listing = path === "/openradar-24h" && search.startsWith("?list-type=2&prefix=");
  const key = listing ? search.slice("?list-type=2&prefix=".length)
    : !search && path.startsWith("/openradar-24h/") ? path.slice("/openradar-24h/".length) : "";
  const match = /^(\d{4})\/(\d{2})\/(\d{2})\/(?:OPERA\/COMP\/OPERA|[A-Z]{2}\/([a-z0-9]{4,5})\/(?:PVOL|SCAN)\/\4)@\1\2\3T\d{2}(.*)$/.exec(key);
  if (!match) return false;
  if (listing) return match[5] === "";
  return match[4] ? /^\d{2}@[\d._-]+@[A-Z\d_]+\.h5$/.test(match[5])
    : /^\d{2}@0@DBZH\.h5$/.test(match[5]);
}

/// Handle one `/proxy/{host}/{path}` request. `fetchInit(host, search, range, path)` adds platform
/// cache hints; `extraHeaders(host, search, path)` adds headers to the response we send back.
export async function handleProxy(request, { fetchInit = () => ({}), extraHeaders = () => ({}), timeoutMs = UPSTREAM_TIMEOUT_MS } = {}) {
  const url = new URL(request.url);
  const rest = url.pathname.slice("/proxy/".length);
  const slash = rest.indexOf("/");
  if (slash < 0) return refused("no path after host");
  const host = rest.slice(0, slash);
  if (!ALLOWED_HOSTS.includes(host)) return refused("host not in allowlist");
  if (request.method !== "GET") return refused("GET only");
  const range = modelRange(request, host);
  if (range === false) return refused("invalid model byte range");

  const path = `/${rest.slice(slash + 1)}`;
  if (host === "s3.r1.cloud.eumetsat.int" && !operaRequest(path, url.search)) {
    return refused("unsupported OPERA request");
  }
  const lookupPath = host === "geocoding.geo.census.gov" ? "/geocoder/locations/onelineaddress"
    : host === "nominatim.openstreetmap.org" ? "/search" : null;
  if (lookupPath && path !== lookupPath) return refused("unsupported address lookup path");
  const target = `https://${host}${path}${url.search}`;
  let upstream;
  try {
    // Only a validated model byte range is forwarded; all other client headers stay private.
    upstream = await fetch(target, {
      headers: {
        "user-agent": USER_AGENT,
        // The public FAA WeatherCams API checks its own site Referer. Never forward the
        // viewer's Referer; use a fixed value for this one allowlisted host only.
        ...(host === "weathercams.faa.gov" ? { referer: "https://weathercams.faa.gov/" } : {}),
        ...(range ? { range } : {}),
      },
      ...(lookupPath ? { cache: "no-store" } : fetchInit(host, url.search, !!range, path)),
      // An allowed upstream must not redirect this proxy to a host outside the allowlist.
      redirect: "manual",
      signal: AbortSignal.any([request.signal, AbortSignal.timeout(timeoutMs)]),
    });
  } catch {
    return badGateway();
  }
  if (!upstream.ok) {
    upstream.body?.cancel().catch(() => {});
    if (upstream.status === 404 && RANGE_HOSTS.has(host) && path.endsWith(".idx")) {
      return new Response('{"error":"model inventory not published"}', {
        status: 404, headers: { "content-type": "application/json", "cache-control": "no-store" },
      });
    }
    if (upstream.status === 429 || upstream.status === 503) {
      const retry = (upstream.headers.get("retry-after") || "").trim();
      const seconds = /^\d+$/.test(retry) ? Number(retry)
        : /^[A-Za-z]{3},/.test(retry) ? (Date.parse(retry) - Date.now()) / 1000 : NaN;
      return new Response('{"error":"provider temporarily unavailable"}', {
        status: upstream.status,
        headers: { "content-type": "application/json", "cache-control": "no-store",
          "retry-after": String(Number.isFinite(seconds) ? Math.min(86400, Math.max(0, Math.ceil(seconds))) : 30) },
      });
    }
    return badGateway();
  }
  if (range ? upstream.status !== 206 : upstream.status !== 200) {
    upstream.body?.cancel().catch(() => {});
    return badGateway();
  }

  const length = Number(upstream.headers.get("content-length") || 0);
  const limit = lookupPath ? 64 * 1024 : responseLimit(host);
  if (length > limit) {
    upstream.body?.cancel().catch(() => {});
    return refused("response over cap");
  }

  const validators = lookupPath ? {} : validatorsOf(upstream);
  const age = upstream.headers.get("age");
  const date = Date.parse(upstream.headers.get("date") ?? "");
  const headers = {
    "content-type": contentType(upstream.headers.get("content-type") || ""),
    ...(validators.etag ? { etag: validators.etag } : {}),
    ...(validators.lastModified ? { "last-modified": validators.lastModified } : {}),
    // Do not give bytes already resident in the edge cache a fresh browser TTL.
    ...(age && /^\d+$/.test(age) ? { age } : {}),
    ...(Number.isFinite(date) ? { date: new Date(date).toUTCString() } : {}),
    ...(range && upstream.headers.get("content-range") ? { "content-range": upstream.headers.get("content-range") } : {}),
    ...(lookupPath ? { "cache-control": "private, no-store" } : extraHeaders(host, url.search, path)),
  };

  // Answered at the edge: the upstream fetch above was served from `cf.cacheTtl` in the common
  // case, so this costs no origin call and no bytes on the wire back.
  if (!range && !lookupPath && notModified(request, validators)) {
    upstream.body?.cancel().catch(() => {});
    return new Response(null, { status: 304, headers });
  }

  return new Response(upstream.body ? capped(upstream.body, limit) : null, { status: range ? 206 : 200, headers });
}
