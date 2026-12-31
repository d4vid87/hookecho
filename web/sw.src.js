// Service worker: app-shell and map cache, plus opted-in saved-place warnings.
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
// Only direct page references appear in HTML. Their content hashes pin the
// rest of the module graph, which still goes through cache.addAll before activation.
const PAGE_ASSETS = __PAGE_ASSETS__;

// Named for the shell it holds, so installing a new worker never collides with the old cache and
// the activate step can delete every cache that is not this one.
const CACHE = "shell-" + __VERSION__;

// Survives deploys — the tiles in it are not versioned by our build, and throwing them away
// because the wasm changed would be pure waste.
const TILES = "tiles-v3";
const PUSH_PREFERENCES = "hookecho-web-push-v1";

// Roughly a few hundred MB of raster at worst, which is well inside a normal origin quota and
// small enough that trimming stays cheap. Cache.keys() is insertion-ordered, so the oldest
// entries are the first ones — evicting from the front is FIFO with no bookkeeping to store.
const TILE_BYTES = 250 * 1024 * 1024;
const MAX_TILE_BYTES = 8 * 1024 * 1024;
const MAX_TILE_WRITES = 8;
const TILE_SIZE = "x-hookecho-cache-bytes";
let pendingTileWrites = 0;
let tileWrites = Promise.resolve();
let tileSizes = null;
let tileBytesUsed = 0;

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
  if (chunks.length === 1) return chunks[0];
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

// Cache.keys() carries request headers. Read the size there on worker restart,
// without opening every tile. Older entries only have the response header.
async function indexTiles(cache) {
  const keys = await cache.keys();
  const sizes = new Map();
  const legacy = [];
  for (const key of keys) {
    const size = Number(key.headers.get(TILE_SIZE));
    // Reserve the slot before any async reads so eviction stays FIFO.
    sizes.set(key.url, size);
    if (!Number.isSafeInteger(size) || size <= 0 || size > MAX_TILE_BYTES) legacy.push(key);
  }
  for (let i = 0; i < legacy.length; i += MAX_TILE_WRITES) {
    const batch = legacy.slice(i, i + MAX_TILE_WRITES);
    const lengths = await Promise.all(batch.map(async key => {
      const stored = await cache.match(key);
      return Number(stored?.headers.get(TILE_SIZE));
    }));
    for (const [j, key] of batch.entries()) {
      const size = lengths[j];
      if (!Number.isSafeInteger(size) || size <= 0) {
        await cache.delete(key);
        sizes.delete(key.url);
      } else sizes.set(key.url, size);
    }
  }
  tileBytesUsed = 0;
  for (const size of sizes.values()) tileBytesUsed += size;
  tileSizes = sizes;
}

// Serialize quota accounting and eviction; cache failures must never delay map display.
async function storeTile(request, responseHeaders, bytes) {
  const c = await caches.open(TILES);
  if (!tileSizes) await indexTiles(c);
  const headers = new Headers(responseHeaders);
  headers.set(TILE_SIZE, String(bytes.byteLength));
  // Only the local cache key receives the metadata. Preserve request headers
  // used by Vary and keep the response header for older app versions.
  const key = new Request(request.url, {headers: request.headers});
  key.headers.set(TILE_SIZE, String(bytes.byteLength));
  // Stored bytes are already decoded by fetch; don't retain transport compression metadata.
  headers.delete("content-encoding");
  headers.delete("content-length");
  const growth = bytes.byteLength - (tileSizes.get(request.url) || 0);
  if (tileBytesUsed + growth > TILE_BYTES) {
    for (const [url, size] of tileSizes) {
      if (url === request.url) continue;
      await c.delete(url);
      tileSizes.delete(url);
      tileBytesUsed -= size;
      if (tileBytesUsed + growth <= TILE_BYTES) break;
    }
  }
  await c.put(key, new Response(bytes, { headers }));
  tileBytesUsed += growth;
  tileSizes.delete(request.url);
  tileSizes.set(request.url, bytes.byteLength);
}

self.addEventListener("install", (e) => {
  // The new worker takes over on the next navigation, not this one — the running page is already
  // wired to the glue it booted with, and swapping the wasm underneath it would break it.
  e.waitUntil((async () => {
    // A previously installed worker can update during a Lite navigation, even
    // though Lite never registers one. Avoid caching the full engine on fridges.
    if (/\bFamily[ _-]*Hub\b/i.test(self.navigator?.userAgent)) return;
    const cache = await caches.open(CACHE);
    try {
      await cache.addAll(SHELL);
      const page = await cache.match('/');
      const html = await page.text();
      // A deploy racing installation must not mix its index with this worker's bundle.
      if (!page.headers.get('content-type')?.includes('text/html') ||
          PAGE_ASSETS.filter(path => path.startsWith('/dist/'))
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
          keys.filter((k) => k !== CACHE && k !== TILES && k !== PUSH_PREFERENCES && k !== "hookecho-offline-maps-v1" && !k.startsWith("hookecho-offline-maps-v1-") && !k.startsWith("voice-"))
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
  // Push state is live, and the local preference cache is private to the app and push handler.
  if (url.origin === self.location.origin && url.pathname.startsWith("/web-push/")) return;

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
  // The local Broadcast launcher redirects to a separate loopback origin.
  if (url.pathname.startsWith("/lite/") || url.pathname === "/broadcast/") return;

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

const nwsBulletinId = value => typeof value === "string" && /^[\w.:-]{1,256}$/.test(value);

// Some workers expose only registration.showNotification. If permission
// is available, a reset to the default state also revokes a previous grant.
const pushAllowed = () => !globalThis.Notification || Notification.permission === "granted";

async function currentBulletin(warning, delivery) {
  const query = new URLSearchParams({ incident: warning.incident, bulletin: warning.bulletin });
  const deadline = Math.min(warning.expires, warning.validUntil);
  for (const delay of [0, 500, 1500]) {
    if (Date.now() + delay >= deadline) return false;
    if (delay) await new Promise(resolve => setTimeout(resolve, delay));
    const remaining = deadline - Date.now();
    if (remaining <= 0 || !pushAllowed()) return false;
    try {
      // Pushes may retry out of arrival order. Sequence the actual requests.
      if (delivery) delivery.check = ++delivery.queue.checks;
      const response = await fetch("/web-push/current?" + query, {
        cache: "no-store", signal: AbortSignal.timeout(Math.min(5000, remaining)),
      });
      if (response.ok) {
        const { bulletin } = await response.json();
        // Only an explicit null rules out earlier checks for this bulletin.
        return bulletin === null ? null : bulletin === warning.bulletin;
      }
      if (response.status < 500 && response.status !== 408) return false;
    } catch { /* A transient offline or timeout failure may recover within the original TTL. */ }
  }
  return false;
}

// Validate concurrently. Only serialize the notification lookup and display.
// A stale or failed delivery must not supersede a verified one.
const pendingDisplays = new Map();

function superseded({queue, check}, bulletin) {
  return check < (queue.inactive.get(bulletin) ?? 0) ||
    (check < queue.verified && queue.bulletin !== bulletin);
}

async function displayWarning(warning, tag, delivery) {
  if (superseded(delivery, warning.bulletin)) return;
  const shown = await self.registration.getNotifications({ tag });
  // Read consent last, including any changes made during notification lookup.
  const preferences = await caches.open(PUSH_PREFERENCES);
  const saved = await (await preferences.match("/web-push/local-state"))?.json();
  const matched = saved?.filter(p => warning.places.some(q => q.id === p.id && q.revision === p.revision));
  if (!matched?.length || Math.min(warning.expires, warning.validUntil) <= Date.now()) return;
  // A second delivery of the same bulletin may cover a newly added place.
  const revisions = matched.map(p => JSON.stringify([p.id, p.revision]));
  if (shown.some(({data}) => data?.bulletin === warning.bulletin &&
      (Array.isArray(data.revisions) ? revisions.every(key => data.revisions.includes(key))
        : warning.change !== "Newly covered place"))) return;
  const label = matched.map(p => p.nickname).filter(Boolean).join(", ") || "one of your saved places";
  const until = new Date(warning.expires).toLocaleTimeString([], {
    hour: "numeric", minute: "2-digit", timeZoneName: "short",
  });
  const change = ["Updated instructions", "Increased damage threat", "Newly covered place"].includes(warning.change)
    ? warning.change + " · " : "";
  if (superseded(delivery, warning.bulletin) ||
      !pushAllowed() ||
      Math.min(warning.expires, warning.validUntil) <= Date.now()) return;
  await self.registration.showNotification(warning.hazard + " — " + label, {
    body: change + "NWS warning until " + until + ". Tap for the bulletin.",
    icon: "/icon-192.png",
    tag,
    renotify: Boolean(change),
    data: { hookechoPush: true, bulletin: warning.bulletin, revisions, places: matched.map(p => p.id) },
  });
}

self.addEventListener("push", (event) => {
  event.waitUntil((async () => {
    const warning = event.data?.json();
    if (!pushAllowed() ||
        !nwsBulletinId(warning?.incident) || !nwsBulletinId(warning.bulletin) ||
        !["Tornado Warning", "Severe Thunderstorm Warning"].includes(warning.hazard) ||
        !/^[a-f0-9]{32}$/.test(warning.tag) || !Array.isArray(warning.places) ||
        !(warning.expires > Date.now() && warning.validUntil > Date.now())) return;

    const tag = "hookecho-push-" + warning.tag;
    const queue = pendingDisplays.get(tag) ?? {
      pending: 0, checks: 0, verified: 0, bulletin: null, inactive: new Map(), tail: Promise.resolve(),
    };
    pendingDisplays.set(tag, queue);
    const delivery = { queue, check: 0 };
    queue.pending++;
    try {
      const current = await currentBulletin(warning, delivery);
      if (current === null) {
        const previous = queue.inactive.get(warning.bulletin) ?? 0;
        queue.inactive.set(warning.bulletin, Math.max(previous, delivery.check));
      }
      if (!current || superseded(delivery, warning.bulletin)) return;
      // A confirmed replacement retires older checks even if it arrived
      // too late to display its own notification.
      if (delivery.check > queue.verified) {
        queue.verified = delivery.check;
        queue.bulletin = warning.bulletin;
      }
      if (Math.min(warning.expires, warning.validUntil) <= Date.now()) return;
      queue.tail = queue.tail.catch(() => {}).then(() => displayWarning(warning, tag, delivery));
      await queue.tail;
    } finally {
      if (--queue.pending === 0) pendingDisplays.delete(tag);
    }
  })().catch(() => { /* Malformed, stale, or offline: no weather message can be confirmed. */ }));
});

self.addEventListener("notificationclick", (event) => {
  const data = event.notification.data;
  if (!data?.hookechoPush || !nwsBulletinId(data.bulletin)) return;
  event.notification.close();
  event.waitUntil((async () => {
    const target = new URL("/", self.location.origin);
    target.searchParams.set("bulletin", data.bulletin);
    const windows = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
    const existing = windows.find(client => client.url === target.href);
    if (existing) return existing.focus();
    const app = windows.find(client => {
      const url = new URL(client.url);
      return url.origin === target.origin && (url.pathname === "/" || url.pathname === "/index.html");
    });
    if (app) {
      const navigated = await app.navigate(target.href).catch(() => null);
      if (navigated) return navigated.focus();
    }
    return self.clients.openWindow(target.href);
  })());
});
