// `node --test web/_worker.js/proxy-core.test.mjs`
//
// The proxy is the one piece of this repo with no Rust test behind it, and the parts worth
// pinning are pure: which host is refused, which TTL a URL gets, and when a conditional request
// is allowed to become a 304. Upstream is a stub — nothing here touches the network.

import { test } from "node:test";
import assert from "node:assert/strict";
import { cacheSeconds, handleProxy, notModified } from "./proxy-core.js";

const upstream = (headers = {}, body = "hello") =>
  new Response(body, { headers: { "content-type": "application/json", ...headers } });

// Stand in for the platform `fetch` handleProxy calls, remembering what it was asked for.
function stubFetch(response) {
  const calls = [];
  globalThis.fetch = async (url, init) => {
    calls.push({ url, init });
    return response;
  };
  return calls;
}

const ask = (path, headers = {}) =>
  new Request(`https://example.test/proxy/${path}`, { headers });

const proxy = (request) =>
  handleProxy(request, {
    extraHeaders: (host, search, path) => ({ "cache-control": `public, max-age=${cacheSeconds(host, search, path)}` }),
  });

test("OPERA permits hourly listings, large Dutch PVOLs, scans and reflectivity composites only", async () => {
  const host = "s3.r1.cloud.eumetsat.int";
  const bucket = "openradar-24h";
  const prefix = "2026/12/13/NL/nldhl/PVOL/nldhl@20261213T03";
  const listing = `${bucket}?list-type=2&prefix=${prefix}`;
  const volume = `${bucket}/${prefix}00@0.3_0.8@DBZH_VRADH.h5`;
  for (const path of [listing, volume, `${bucket}/2026/12/13/NL/nlhrw/PVOL/nlhrw@20261213T0315@0.3@DBZH.h5`,
    `${bucket}/2026/12/13/SE/seang/SCAN/seang@20261213T0330@-0.5@DBZH_TH_VRADH.h5`,
    `${bucket}?list-type=2&prefix=2026/12/13/OPERA/COMP/OPERA@20261213T03`,
    `${bucket}/2026/12/13/OPERA/COMP/OPERA@20261213T0315@0@DBZH.h5`]) {
    const calls = stubFetch(upstream(path.includes("/PVOL/") && path.endsWith(".h5")
      ? { "content-length": String(48 * 1024 * 1024) } : {}));
    assert.equal((await proxy(ask(`${host}/${path}`))).status, 200, path);
    assert.equal(calls[0].url, `https://${host}/${path}`);
  }
  const calls = stubFetch(upstream());
  for (const path of [bucket, "other-bucket/", `${bucket}?list-type=2`, `${listing}&prefix=other`,
    `${volume}?versionId=other`, volume.replace("nldhl@", "nlhrw@"), volume.replace(".h5", ".tiff"),
    volume.replace("/PVOL/", "/PVOL%2f/"), `${bucket}/2026/12/13/OPERA/COMP/OPERA@20261213T0315@0@RATE.h5`]) {
    assert.equal((await proxy(ask(`${host}/${path}`))).status, 403, path);
  }
  assert.equal(calls.length, 0);
});

test("a proxied response carries the edge TTL and the upstream validators", async () => {
  stubFetch(upstream({ etag: '"abc"', "last-modified": "Wed, 27 Aug 2026 10:00:00 GMT" }));
  const res = await proxy(ask("api.weather.gov/alerts/active"));
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("cache-control"), "public, max-age=15");
  assert.equal(res.headers.get("etag"), '"abc"');
  assert.equal(res.headers.get("last-modified"), "Wed, 27 Aug 2026 10:00:00 GMT");
  assert.equal(await res.text(), "hello");
});

test("a matching If-None-Match is answered 304, bodyless, still with the TTL", async () => {
  stubFetch(upstream({ etag: '"abc"' }));
  const res = await proxy(ask("api.weather.gov/alerts/active", { "if-none-match": 'W/"abc"' }));
  assert.equal(res.status, 304);
  assert.equal(res.body, null);
  assert.equal(res.headers.get("cache-control"), "public, max-age=15");
});

test("cached upstream age is preserved on bodies and 304s instead of restarting freshness", async () => {
  for (const conditional of [false, true]) {
    stubFetch(upstream({ etag: '"abc"', age: "14", date: "Wed, 18 Nov 2026 12:00:00 GMT" }));
    const res = await proxy(ask("api.weather.gov/alerts/active", conditional ? { "if-none-match": '"abc"' } : {}));
    assert.equal(res.status, conditional ? 304 : 200);
    assert.equal(res.headers.get("age"), "14");
    assert.equal(res.headers.get("date"), "Wed, 18 Nov 2026 12:00:00 GMT");
    assert.equal(res.headers.get("cache-control"), "public, max-age=15");
  }
});

test("malformed cache clocks are not forwarded as valid HTTP headers", async () => {
  stubFetch(upstream({ age: "-4", date: "invalid" }));
  const res = await proxy(ask("api.weather.gov/alerts/active"));
  assert.equal(res.headers.get("age"), null);
  assert.equal(res.headers.get("date"), null);
});

test("unsolicited partial radar responses cannot become cached complete objects", async () => {
  stubFetch(new Response("partial", { status: 206, headers: { "content-range": "bytes 0-6/100" } }));
  const res = await proxy(ask("unidata-nexrad-level2.s3.amazonaws.com/volume"));
  assert.equal(res.status, 502);
  assert.equal(res.headers.get("cache-control"), "no-store");
});

test("the client's conditional headers are never forwarded upstream", async () => {
  const calls = stubFetch(upstream({ etag: '"abc"' }));
  await proxy(ask("api.weather.gov/alerts/active", { "if-none-match": '"abc"', cookie: "s=1" }));
  assert.deepEqual(Object.keys(calls[0].init.headers), ["user-agent"]);
});

test("FAA WeatherCams gets only its required fixed site Referer", async () => {
  const calls = stubFetch(upstream());
  await proxy(ask("weathercams.faa.gov/api/sites?zoom=10", { referer: "https://attacker.example/", cookie: "secret" }));
  assert.equal(calls[0].init.headers.referer, "https://weathercams.faa.gov/");
  assert.equal(calls[0].init.headers.cookie, undefined);
  const imageCalls = stubFetch(upstream());
  await proxy(ask("images.wcams-static.faa.gov/sample.jpg", { referer: "https://attacker.example/" }));
  assert.equal(imageCalls[0].init.headers.referer, undefined);
});

test("upstream redirects cannot escape the host allowlist", async () => {
  const calls = stubFetch(new Response(null, {
    status: 302,
    headers: { location: "https://evil.example/secret" },
  }));
  const res = await proxy(ask("api.weather.gov/alerts/active"));
  assert.equal(calls[0].init.redirect, "manual");
  assert.equal(res.status, 502);
});

test("a stale validator still gets the body", async () => {
  stubFetch(upstream({ etag: '"new"' }));
  const res = await proxy(ask("api.weather.gov/alerts/active", { "if-none-match": '"old"' }));
  assert.equal(res.status, 200);
  assert.equal(await res.text(), "hello");
});

test("no upstream validator means no 304 is possible", () => {
  const req = ask("x/y", { "if-none-match": '"abc"' });
  assert.equal(notModified(req, { etag: null, lastModified: null }), false);
});

test("If-Modified-Since compares by date, not by string", () => {
  const at = "Wed, 27 Aug 2026 10:00:00 GMT";
  const later = "Wed, 27 Aug 2026 11:00:00 GMT";
  assert.equal(notModified(ask("x/y", { "if-modified-since": later }), { lastModified: at }), true);
  assert.equal(notModified(ask("x/y", { "if-modified-since": at }), { lastModified: later }), false);
});

test("the TTL table is the one the app's cadences were chosen against", () => {
  assert.equal(cacheSeconds("unidata-nexrad-level2.s3.amazonaws.com", ""), 3600);
  assert.equal(cacheSeconds("unidata-nexrad-level2.s3.amazonaws.com", "?list-type=2"), 15);
  assert.equal(cacheSeconds("maps.dwd.de", "?TIME=2026"), 300);
  assert.equal(cacheSeconds("maps.dwd.de", "?LAYERS=rv"), 15);
  for (const layer of [0, 1]) {
    assert.equal(cacheSeconds("mapservices.weather.noaa.gov", "", `/eventdriven/rest/services/WWA/watch_warn_adv/MapServer/${layer}/query`), 30);
  }
  assert.equal(cacheSeconds("mapservices.weather.noaa.gov", "", "/tropical/"), 300);
  assert.equal(cacheSeconds("tgftp.nws.noaa.gov", ""), 300);
  assert.equal(cacheSeconds("cwwp2.dot.ca.gov", ""), 60);
});

test("mutable Level III latest pointers refresh without shortening historical objects", async () => {
  stubFetch(upstream({}, "new radar product"));
  const response = await proxy(ask("tgftp.nws.noaa.gov/SL.us008001/DF.of/DC.radar/DS.p59hi/SI.ktlx/sn.last"));
  assert.equal(response.headers.get("cache-control"), "public, max-age=15");
  assert.equal(cacheSeconds("tgftp.nws.noaa.gov", "", "/SL.us008001/DF.of/DC.radar/DS.p59hi/SI.ktlx/sn.0001"), 300);
  assert.equal(cacheSeconds("unidata-nexrad-level2.s3.amazonaws.com", "", "/2026/11/18/KTLX/KTLX20261118_120000_V06"), 3600);
});

test("the trust boundary is unchanged", async () => {
  stubFetch(upstream());
  assert.equal((await proxy(ask("evil.example/x"))).status, 403);
  assert.equal((await proxy(ask("api.weather.gov"))).status, 403);
  const post = new Request("https://example.test/proxy/api.weather.gov/x", { method: "POST" });
  assert.equal((await proxy(post)).status, 403);
});

test("address search reaches Nominatim through the browser proxy", async () => {
  const calls = stubFetch(upstream({}, '[{"lat":"39.2908833","lon":"-76.6107116"}]'));
  const res = await proxy(ask("nominatim.openstreetmap.org/search?q=100+N+Holliday+St+Baltimore+MD&format=json&limit=1"));
  assert.equal(res.status, 200);
  assert.match(calls[0].url, /^https:\/\/nominatim\.openstreetmap\.org\/search\?/);
  assert.equal(calls[0].init.headers["user-agent"].includes("hookecho"), true);
  assert.equal(res.headers.get("cache-control"), "private, no-store");
  assert.equal(calls[0].init.cache, "no-store");
});

test("the Census address fallback exposes only the single-address endpoint without caching", async () => {
  const host = "geocoding.geo.census.gov";
  const path = "/geocoder/locations/onelineaddress";
  const calls = stubFetch(upstream({ etag: '"address"' }, '{"result":{"addressMatches":[]}}'));
  const res = await handleProxy(ask(host + path + "?address=917+County+Road+2108+Greenville+TX", { "if-none-match": '"address"' }), {
    fetchInit: () => ({ cf: { cacheEverything: true } }),
    extraHeaders: () => ({ "cache-control": "public, max-age=300" }),
  });
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("cache-control"), "private, no-store");
  assert.equal(res.headers.has("etag"), false);
  assert.equal(calls[0].init.cache, "no-store");
  assert.equal(calls[0].init.cf, undefined);
  assert.equal((await proxy(ask(host + "/geocoder/locations/addressbatch"))).status, 403);
  assert.equal(calls.length, 1);
});

test("model byte ranges reach the upstream and remain partial responses", async () => {
  const calls = stubFetch(new Response("GRIB", { status: 206, headers: { "content-range": "bytes 0-3/100" } }));
  const res = await proxy(ask("noaa-gfs-bdp-pds.s3.amazonaws.com/model.grib2", { range: "bytes=0-3", cookie: "secret" }));
  assert.equal(res.status, 206);
  assert.equal(res.headers.get("content-range"), "bytes 0-3/100");
  assert.equal(await res.text(), "GRIB");
  assert.deepEqual(calls[0].init.headers, { "user-agent": calls[0].init.headers["user-agent"], range: "bytes=0-3" });
});

test("GEFS permits inventories and validated ensemble ranges", async () => {
  const host = "noaa-gefs-pds.s3.amazonaws.com";
  stubFetch(upstream({}, "inventory"));
  assert.equal((await proxy(ask(host + "/geavg.t12z.pgrb2s.0p25.f006.idx"))).status, 200);
  const range = "bytes=4064801-4064804";
  const contentRange = "bytes 4064801-4064804/19200000";
  const calls = stubFetch(new Response("GRIB", { status: 206, headers: { "content-range": contentRange } }));
  const response = await proxy(ask(host + "/geavg.t12z.pgrb2s.0p25.f006", { range }));
  assert.equal(response.status, 206);
  assert.equal(calls[0].init.headers.range, range);
  assert.equal(response.headers.get("content-range"), contentRange);
  assert.equal((await proxy(ask(host + "/model", { range: "bytes=0-67108864" }))).status, 403);
  assert.equal(calls.length, 1);
});

test("RRFS and REFS support both indexes and validated model ranges", async () => {
  const host = "noaa-rrfs-ops-pds.s3.amazonaws.com";
  stubFetch(upstream({}, "index"));
  assert.equal((await proxy(ask(host + "/rrfs.grib2.idx"))).status, 200);
  const calls = stubFetch(new Response("GRIB", { status: 206, headers: { "content-range": "bytes 10-13/100" } }));
  const res = await proxy(ask(host + "/refs.grib2", { range: "bytes=10-13" }));
  assert.equal(res.status, 206);
  assert.equal(calls[0].init.headers.range, "bytes=10-13");
  assert.equal(res.headers.get("content-range"), "bytes 10-13/100");
});

test("IEM catalogue and volume URLs are allowed without caching the head for five minutes", async () => {
  for (const path of ["dir.list", "KTLX_20261031_191524.bz2"]) {
    const calls = stubFetch(upstream({}, "radar"));
    const res = await proxy(ask("mesonet-nexrad.agron.iastate.edu/level2/raw/KTLX/" + path));
    assert.equal(res.status, 200);
    assert.match(res.headers.get("cache-control"), /max-age=15(?:,|$)/);
    assert.equal(calls.length, 1);
  }
});

test("ordinary radar objects ignore browser resume ranges", async () => {
  const calls = stubFetch(upstream({}, "TDWR"));
  const res = await proxy(ask("unidata-nexrad-level3.s3.amazonaws.com/DFW_TZ1_2026_10_15_18_26_23", { range: "bytes=0-100" }));
  assert.equal(res.status, 200);
  assert.equal(calls[0].init.headers.range, undefined);
});

test("RTMA host is permitted, but malformed or oversized ranges are refused", async () => {
  const calls = stubFetch(new Response("idx"));
  assert.equal((await proxy(ask("nomads.ncep.noaa.gov/pub/data/file.idx"))).status, 200);
  assert.equal(calls.length, 1);
  for (const range of ["bytes=4-1", "bytes=0-abc", "bytes=0-67108864", "bytes=0-1,3-4"]) {
    assert.equal((await proxy(ask("noaa-gfs-bdp-pds.s3.amazonaws.com/file", { range }))).status, 403);
  }
  assert.equal(calls.length, 1);
});

test("daytime GOES imagery may exceed the general feed cap", async () => {
  stubFetch(upstream({ "content-length": String(70 * 1024 * 1024) }));
  assert.equal((await proxy(ask("noaa-goes19.s3.amazonaws.com/daytime.nc"))).status, 200);
  stubFetch(upstream({ "content-length": String(70 * 1024 * 1024) }));
  assert.equal((await proxy(ask("noaa-hrrr-bdp-pds.s3.amazonaws.com/large.grib2"))).status, 403);
});

test('throttling stays retryable without forwarding provider error bodies or cache headers', async () => {
  for (const status of [429, 503]) {
    const response = new Response('private provider details', {status, headers: {
      'retry-after': '120', 'set-cookie': 'secret', 'cache-control': 'public, max-age=600',
    }});
    stubFetch(response);
    const res = await proxy(ask('api.weather.gov/alerts/active'));
    assert.equal(res.status, status);
    assert.equal(res.headers.get('retry-after'), '120');
    assert.equal(res.headers.get('cache-control'), 'no-store');
    assert.equal(res.headers.get('set-cookie'), null);
    assert(!((await res.text()).includes('private')));
  }
});

test('unsafe Retry-After values are replaced and HTTP dates are normalized', async () => {
  for (const [value, expected] of [['garbage', 30], ['-9', 30], ['999999999', 86400]]) {
    stubFetch(new Response(null, {status: 429, headers: {'retry-after': value}}));
    assert.equal((await proxy(ask('api.weather.gov/alerts'))).headers.get('retry-after'), String(expected));
  }
  stubFetch(new Response(null, {status: 503, headers: {'retry-after': new Date(Date.now() + 60000).toUTCString()}}));
  const retry = Number((await proxy(ask('api.weather.gov/alerts'))).headers.get('retry-after'));
  assert(retry >= 59 && retry <= 60);
});

test('upstream deadline and caller cancellation both abort pending fetches', async () => {
  let signal;
  globalThis.fetch = async (_url, init) => {
    signal = init.signal;
    return new Promise((_, reject) => {
      if (signal.aborted) reject(signal.reason);
      else signal.addEventListener('abort', () => reject(signal.reason), {once: true});
    });
  };
  // Keep Node alive while the platform timeout (an unref'ed timer) fires.
  const keepAlive = setTimeout(() => {}, 1000);
  try {
    const result = await handleProxy(ask('api.weather.gov/alerts'), {timeoutMs: 10});
    assert.equal(result.status, 502);
    assert.equal(signal.reason.name, 'TimeoutError');
    const controller = new AbortController();
    const pending = handleProxy(new Request('https://example.test/proxy/api.weather.gov/alerts', {signal: controller.signal}));
    controller.abort();
    assert.equal((await pending).status, 502);
    assert.equal(signal.reason.name, 'AbortError');
  } finally { clearTimeout(keepAlive); }
});

test('the deadline remains active while the response body streams', async () => {
  globalThis.fetch = async (_url, {signal}) => new Response(new ReadableStream({start(controller) {
    controller.enqueue(new Uint8Array([1]));
    signal.addEventListener('abort', () => controller.error(signal.reason), {once: true});
  }}));
  const keepAlive = setTimeout(() => {}, 1000);
  try {
    const result = await handleProxy(ask('api.weather.gov/alerts'), {timeoutMs: 10});
    await assert.rejects(result.arrayBuffer(), {name: 'TimeoutError'});
  } finally { clearTimeout(keepAlive); }
});

test('a broken error body can be discarded without an unhandled cancellation rejection', async () => {
  stubFetch(new Response(new ReadableStream({start(controller) {controller.error(new Error('connection lost'));}}),
    {status: 503, headers: {'retry-after': '1'}}));
  const result = await proxy(ask('api.weather.gov/alerts'));
  assert.equal(result.status, 503);
  assert.equal(result.headers.get('retry-after'), '1');
  assert.deepEqual(await result.json(), {error: 'provider temporarily unavailable'});
});

test("missing model inventories can fall back without hiding service errors", async () => {
  const host = "noaa-nbm-grib2-pds.s3.amazonaws.com";
  for (const [suffix, status, expected] of [[".idx", 404, 404], ["", 404, 502], [".idx", 500, 502]]) {
    stubFetch(new Response("private", {status}));
    const result = await proxy(ask(host + "/test.grib2" + suffix));
    assert.equal(result.status, expected);
    assert.doesNotMatch(await result.text(), /private/);
    if (expected === 404) assert.equal(result.headers.get("cache-control"), "no-store");
  }
});

test("TxDOT catalogs and stills use the camera refresh cadence", async () => {
  const calls = stubFetch(upstream());
  const path = "its.txdot.gov/its/DistrictIts/GetCctvSnapshotByIcdId?icdId=IH20+%40+Dallas-Tarrant+CL&districtCode=DAL";
  const result = await proxy(ask(path));
  assert.equal(result.status, 200);
  assert.equal(calls[0].url, "https://" + path);
  assert.equal(cacheSeconds("its.txdot.gov"), 60);
  assert.equal(cacheSeconds("www.spotternetwork.org"), 60);
  assert.equal((await proxy(ask("its.txdot.gov.example.test/camera"))).status, 403);
});
