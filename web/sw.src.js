// Service worker: app-shell precache, nothing else.
//
// web/sw.js is generated from this file by scripts/web/build.sh, which substitutes SHELL with the
// content-hashed asset list of the build that produced it. That list is the version: a new build
// is a new script body, which is what makes the browser install a new worker at all.
//
// Basemap tiles get a second, persistent cache. They are the one thing the app fetches over and
// over that never changes — a road at z9 is the same road next week — and without a filesystem
// behind `paths::cache_dir()` the web build otherwise re-downloads the entire visible map on
// every cold start.
//
// ponytail: radar, satellite and everything through /proxy stay on the network. A cached radar
// frame is a wrong radar frame, and the win here is geography, which is static by definition.

// Replaced at build time. Every entry is either a content-hashed bundle file or the page
// itself, which is revalidated on every navigation.
const SHELL = __SHELL__;

// Named for the shell it holds, so installing a new worker never collides with the old cache and
// the activate step can delete every cache that is not this one.
const CACHE = "shell-" + __VERSION__;

// Survives deploys — the tiles in it are not versioned by our build, and throwing them away
// because the wasm changed would be pure waste.
const TILES = "tiles-v3";

// Roughly a few hundred MB of raster at worst, which is well inside a normal origin quota and
// small enough that trimming stays cheap. Cache.keys() is insertion-ordered, so the oldest
// entries are the first ones — evicting from the front is FIFO with no bookkeeping to store.
const TILE_BYTES = 250 * 1024 * 1024;
const MAX_TILE_BYTES = 8 * 1024 * 1024;
const MAX_TILE_WRITES = 8;
let pendingTileWrites = 0;
let tileWrites = Promise.resolve();
let tileSizes = null;

// Is this an XYZ tile (or the glyphs and sprites a vector basemap needs to draw one)? Matched on
// URL shape rather than a host list: the app ships a dozen basemaps and lets the user paste their
// own template, most of them arrive rewritten as `/proxy/<host>/…` rather than cross-origin, and a
// host allowlist here would silently fall out of step with tiles.rs and proxy-core.js both.
//
// Shape is also what keeps radar out. A volume through the same proxy is
// `/proxy/…/KTLX/KTLX20260825_…`, which has no tile coordinate and no tile extension, so it never
// matches — the rule that keeps live data on the network is structural, not a host check.
//
// Keyed hosts (Mapbox, MapTiler) carry the user's key in the query, which becomes part of the
// cache key. That is the same place the browser's own HTTP cache already keeps it — origin-private
// storage on the user's machine — and nothing is ever sent anywhere new.
function isTile(url) {
  const p = url.pathname;
  return (
    /\/\d+\/\d+\/\d+(@\dx)?(\.[a-z0-9]+)?$/.test(p) ||
    /\.(pbf|mvt)$/.test(p) ||
    /\/fonts?\//.test(p) ||
    /sprite(@\dx)?\.(png|json)$/.test(p)
  );
}

// Read admitted copies immediately: leaving a cloned response unread buffers the entire body.
async function tileBytes(response) {
  const reader = response.body?.getReader();
  if (!reader) return null;
  const chunks = [];
  let length = 0;
  try {
    while (true) {
      const {done, value} = await reader.read();
      if (done) break;
      length += value.byteLength;
      if (length > MAX_TILE_BYTES) {
        // A tee's cancellation can wait for the page's branch; never hold our admission slot for it.
        reader.cancel().catch(() => {});
        return null;
      }
      chunks.push(value);
    }
  } finally { reader.releaseLock(); }
  if (!length) return null;
  const bytes = new Uint8Array(length);
  let offset = 0;
  for (const chunk of chunks) { bytes.set(chunk, offset); offset += chunk.byteLength; }
  return bytes;
}

function validTileBody(path, bytes) {
  if (/\.(png|jpe?g|gif|webp)$/i.test(path)) {
    const startsWith = signature => signature.every((byte, i) => bytes[i] === byte);
    return startsWith([137, 80, 78, 71, 13, 10, 26, 10]) ||
      startsWith([255, 216, 255]) ||
      startsWith([71, 73, 70, 56]) ||
      (startsWith([82, 73, 70, 70]) && bytes[8] === 87 && bytes[9] === 69 &&
       bytes[10] === 66 && bytes[11] === 80);
  }
  // Tile routes can also serve protobufs and sprite JSON. Discard mislabelled HTML/XML bodies.
  return !new TextDecoder().decode(bytes.subarray(0, 512)).trimStart().startsWith('<');
}

function queueTile(request, response, path) {
  const type = response.headers.get('content-type')?.split(';')[0].trim().toLowerCase();
  if (response.status !== 200 || pendingTileWrites >= MAX_TILE_WRITES ||
      type === 'text/html' || type === 'application/xhtml+xml' ||
      Number(response.headers.get('content-length')) > MAX_TILE_BYTES) return;
  let copy;
  try { copy = response.clone(); } catch { return; }
  pendingTileWrites++;
  tileBytes(copy).then(bytes => {
    if (!bytes || !validTileBody(path, bytes)) return;
    const write = tileWrites.then(() => storeTile(request, response.headers, bytes));
    tileWrites = write.catch(() => {});
    return write;
  }).catch(() => {}).finally(() => { pendingTileWrites--; });
}

// Serialize quota accounting and eviction; cache failures must never delay map display.
async function storeTile(request, responseHeaders, bytes) {
  const c = await caches.open(TILES);
  if (!tileSizes) {
    tileSizes = new Map();
    for (const key of await c.keys()) {
      const stored = await c.match(key);
      const size = Number(stored?.headers.get("x-hookecho-cache-bytes"));
      if (!Number.isSafeInteger(size) || size <= 0) await c.delete(key);
      else tileSizes.set(key.url, size);
    }
  }
  const headers = new Headers(responseHeaders);
  headers.set("x-hookecho-cache-bytes", String(bytes.byteLength));
  // Stored bytes are already decoded by fetch; don't retain transport compression metadata.
  headers.delete("content-encoding");
  headers.delete("content-length");
  let total = [...tileSizes.values()].reduce((sum, size) => sum + size, 0)
    - (tileSizes.get(request.url) || 0) + bytes.byteLength;
  for (const [url, size] of tileSizes) {
    if (total <= TILE_BYTES) break;
    if (url === request.url) continue;
    await c.delete(url);
    tileSizes.delete(url);
    total -= size;
  }
  await c.put(request, new Response(bytes, { headers }));
  tileSizes.delete(request.url);
  tileSizes.set(request.url, bytes.byteLength);
}

self.addEventListener("install", (e) => {
  // The new worker takes over on the next navigation, not this one — the running page is already
  // wired to the glue it booted with, and swapping the wasm underneath it would break it.
  e.waitUntil((async () => {
    const cache = await caches.open(CACHE);
    try {
      await cache.addAll(SHELL);
      const page = await cache.match('/');
      const html = await page.text();
      // A deploy racing installation must not mix its index with this worker's bundle.
      if (!page.headers.get('content-type')?.includes('text/html') ||
          SHELL.filter(path => path.startsWith('/dist/') && !path.includes('/snippets/'))
            .some(path => !html.includes(path.slice(1)))) throw new Error('App shell changed during installation');
    } catch (error) {
      await caches.delete(CACHE);
      throw error;
    }
  })());
});

self.addEventListener("activate", (e) => {
  e.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(
          keys.filter((k) => k !== CACHE && k !== TILES && k !== "hookecho-offline-maps-v1" && !k.startsWith("hookecho-offline-maps-v1-") && !k.startsWith("voice-"))
            .map((k) => caches.delete(k)),
        ),
      )
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("fetch", (e) => {
  const req = e.request;
  if (req.method !== "GET") return;
  const url = new URL(req.url);

  if (isTile(url)) {
    // Cache-first, no revalidation: these URLs address fixed content (a tile coordinate, a glyph
    // range, a satellite timestamp), so a hit is the right answer and a conditional request would
    // only spend a round trip to be told so.
    e.respondWith(
      caches.match(req).catch(() => undefined).then(
        (hit) =>
          hit ||
          fetch(req).then((res) => {
            // Persist only responses we can inspect. A provider error must expire with the outage.
            if (res.ok && res.type !== "opaque") {
              // Not waitUntil: by the time this runs the response has usually already been
              // handed to the page, and a settled event rejects it. The worker stays alive for
              // the fetch anyway, and a store that loses the race costs one re-download.
              queueTile(req, res, url.pathname);
            }
            return res;
          }),
      ),
    );
    return;
  }
  // Anything else off-origin is live data going straight to its host — let the browser have it.
  if (url.origin !== self.location.origin) return;
  // What is left under /proxy is live data too, and /geo.json is a different answer for every
  // visitor. Neither is ever served from here.
  if (url.pathname.startsWith("/proxy/") || url.pathname === "/geo.json") return;

  // The lite viewer is a separate page with its own assets and its own reason to exist (a machine
  // that cannot run the app). It stays entirely on the network: the navigate branch below caches
  // whatever it fetched as "/", so a visit here would otherwise serve the lite page as the app's
  // offline shell.
  if (url.pathname.startsWith("/lite/")) return;

  // Keep the installed index paired with its precached assets. A new index belongs to the
  // next worker's install, never this cache; failures must not overwrite the offline shell.
  if (req.mode === "navigate") {
    e.respondWith((async () => {
      let response;
      try {
        response = await fetch(req);
        if (response.ok && response.headers.get('content-type')?.includes('text/html')) return response;
      } catch { /* Use this installed version when the network is unavailable. */ }
      const cache = await caches.open(CACHE);
      return await cache.match('/') || response || Response.error();
    })());
    return;
  }

  // Everything else in the shell is content-hashed, so a hit is by definition the right bytes.
  e.respondWith(caches.match(req).then((r) => r || fetch(req)));
});
