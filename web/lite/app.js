// HookEcho Lite: fetch, loop and chrome. The wasm next door does the decoding and the drawing.
//
// Everything here is plain DOM and fetch on purpose. The page has to run on a machine that cannot
// run the real app, so it carries no framework, no map library and no build step of its own — the
// basemap is <img> tiles positioned by the same Web Mercator math the wasm uses for the radar,
// which is what keeps the two registered without either one knowing about the other.
//
// Every request is same-origin: /proxy/<host>/… through the existing data proxy (same allowlist
// the app uses), plus /geo.json for the opening site. Nothing is sent anywhere else.

const S3 = "/proxy/unidata-nexrad-level3.s3.amazonaws.com";
// USGS The National Map: keyless, US-only (which is exactly the radar network's footprint) and
// under no tile-usage policy this page could violate. Carto's keyless tiles now come back
// watermarked "API KEY REQUIRED", so they are not an option here.
const TILES = "/proxy/basemap.nationalmap.gov/arcgis/rest/services/USGSTopo/MapServer/tile";
const WARN_MS = 90000;
// Lite caches a full RGBA raster per scan, plus two canvases and the projection tables.
const familyHub = globalThis.hookechoFamilyHub;
const FRAMES = familyHub ? 3 : 6;
const FRAME_MS = 125;
const DWELL_MS = 2000; // total time on the newest scan before wrapping
const REFRESH_MS = 120000;
// The CPU paints every pixel of every frame, so the canvas is capped well below a modern desktop
// window. Full screen makes the map bigger up to this, then stops growing.
const MAX_CANVAS = 1400;
const HUB_PIXELS = 1024 * 1024;
// Zoom range: 5 is most of the country, 12 is a few neighbourhoods. The radar itself runs out at
// about 300 km, so anything wider than 6 is mostly basemap.
const MIN_ZOOM = 5;
const MAX_ZOOM = 12;

const el = (id) => document.getElementById(id);
const clampZoom = (z) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, Math.round(z) || 9));
const params = new URLSearchParams(location.search);
// Hero mode: the site embeds this page as the backdrop of its landing hero, so the chrome goes
// away and the page stops touching the parent's history. The radar itself is unchanged — it is
// the real, current scan, which is the whole point of using it as artwork.
const hero = params.get("hero") === "1" || (familyHub && params.has("embed"));

const state = {
  site: null, // { id, city, state, lat, lon }
  product: params.get("prod") === "vel" ? "vel" : "ref",
  zoom: clampZoom(Number(params.get("zoom")) || 9),
  frame: 0,
  times: [],
  keys: [], // the loop's S3 keys, so a refresh can tell what it already has
  playing: true,
  loading: false,
  warnings: [], // [{ event, rings, paint }] already filtered and ordered for the current view
};

// The bytes behind `state.keys`. A new scan lands every four to six minutes and the loop
// refreshes every two, so five of the six frames a refresh wants are the five it is already
// holding — refetching all of them was most of this page's traffic.
const held = new Map(); // key -> Uint8Array

let allSites = [];
let viewer = null;
let ctx = null;

// --- Mercator, the one piece of geography this page needs -------------------------------------

const worldPx = (z) => 256 * 2 ** z;
const lonToX = (lon, z) => ((lon + 180) / 360) * worldPx(z);
const latToY = (lat, z) => {
  const s = Math.sin((lat * Math.PI) / 180);
  return (0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)) * worldPx(z);
};

// --- Chrome -----------------------------------------------------------------------------------

function canvasSize() {
  const { clientWidth: width, clientHeight: height } = el("map");
  if (familyHub) {
    // Scale the entire view together so tiles, radar and warnings stay registered
    // on a portrait screen without rasterizing a full-resolution frame per scan.
    const scale = Math.max(1, width / MAX_CANVAS, height / MAX_CANVAS, Math.sqrt(width * height / HUB_PIXELS));
    el("view").style.transform = `scale(${scale})`;
    return [Math.max(1, Math.floor(width / scale)), Math.max(1, Math.floor(height / scale))];
  }
  const w = Math.min(width, MAX_CANVAS);
  const h = Math.min(height, MAX_CANVAS);
  // ponytail: devicePixelRatio is ignored. The whole point of this page is the machine that
  // struggles; a retina-resolution CPU raster is four times the work for a nicer-looking loop.
  return [Math.max(w, 1), Math.max(h, 1)];
}

// The tile grid is diffed rather than rebuilt. Emptying the host dropped every loaded <img> on
// the floor, so a resize, a fullscreen toggle or the same zoom returned to refetched the lot; the
// tiles that are still wanted are almost always the ones already on screen.
function drawTiles(w, h) {
  const z = state.zoom;
  const host = el("tiles");
  const cx = lonToX(state.site.lon, z);
  const cy = latToY(state.site.lat, z);
  const left = cx - w / 2;
  const top = cy - h / 2;
  const n = 2 ** z;
  const want = new Map(); // src -> [left, top]
  for (let ty = Math.floor(top / 256); ty <= Math.floor((top + h) / 256); ty++) {
    for (let tx = Math.floor(left / 256); tx <= Math.floor((left + w) / 256); tx++) {
      if (ty < 0 || ty >= n) continue;
      // ArcGIS tile URLs are z/y/x, not z/x/y.
      const src = `${TILES}/${z}/${ty}/${((tx % n) + n) % n}`;
      want.set(src, [`${tx * 256 - left}px`, `${ty * 256 - top}px`]);
    }
  }
  // `getAttribute`, not `.src`: the property resolves to an absolute URL and would never match
  // the same-origin path written above.
  for (const img of [...host.children]) {
    const pos = want.get(img.getAttribute("src"));
    if (!pos) {
      img.remove();
      continue;
    }
    [img.style.left, img.style.top] = pos;
    want.delete(img.getAttribute("src"));
  }
  for (const [src, [x, y]] of want) {
    const img = new Image();
    img.loading = "lazy";
    img.alt = "";
    img.src = src;
    img.style.left = x;
    img.style.top = y;
    host.append(img);
  }
}

// Every other NEXRAD in the current view, as a button that switches to it. This is the map
// equivalent of the site picker: on a wide view you can see the neighbouring radar's storms
// arriving and go straight to the site that has them close in.
function drawMarkers(w, h) {
  const host = el("markers");
  host.textContent = "";
  if (!allSites.length) return;
  const z = state.zoom;
  const left = lonToX(state.site.lon, z) - w / 2;
  const top = latToY(state.site.lat, z) - h / 2;
  for (const s of allSites) {
    if (s.id === state.site.id) continue;
    const x = lonToX(s.lon, z) - left;
    const y = latToY(s.lat, z) - top;
    // A margin keeps a marker from hanging half off the edge where it cannot be read.
    if (x < 12 || y < 12 || x > w - 12 || y > h - 12) continue;
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = s.id;
    b.title = `Switch to ${s.city} (${s.id})`;
    b.style.left = `${x}px`;
    b.style.top = `${y}px`;
    b.addEventListener("click", () => goToSite(s));
    host.append(b);
  }
}

async function goToSite(site) {
  state.site = site;
  el("site").value = site.id;
  applyView();
  permalink();
  await Promise.all([loadLoop(true), loadWarnings()]);
}

let lastView;
function applyView() {
  const [w, h] = canvasSize();
  const key = [w, h, state.site.id, state.site.lat, state.site.lon, state.zoom].join("/");
  if (key === lastView) return false;
  lastView = key;
  el("view").style.width = `${w}px`;
  el("view").style.height = `${h}px`;
  for (const id of ["radar", "warn"]) {
    const c = el(id);
    c.width = w;
    c.height = h;
  }
  showRange(w);
  ctx = el("radar").getContext("2d");
  viewer.set_view(state.site.lat, state.site.lon, w, h, state.zoom);
  drawTiles(w, h);
  drawMarkers(w, h);
  drawWarnings();
  return true;
}

// How wide the view actually is, which is the thing a zoom control is really setting. Web Mercator
// scale is latitude-dependent, so this is computed rather than labelled per preset.
function showRange(widthPx) {
  const kmPerPx =
    ((40075.017 * Math.cos((state.site.lat * Math.PI) / 180)) / worldPx(state.zoom)) * 1;
  const km = Math.round(widthPx * kmPerPx);
  el("range").textContent = km >= 100 ? `${Math.round(km / 10) * 10} km` : `${km} km`;
}

// The one place a zoom change happens, however it was asked for.
function setZoom(z) {
  const next = clampZoom(z);
  if (next === state.zoom) return;
  state.zoom = next;
  applyView();
  permalink();
  if (ctx) viewer.render(ctx, state.frame);
}

function permalink() {
  if (hero) return; // an iframe rewriting its own URL is noise nobody can see
  const u = new URL(location.href);
  if (familyHub) u.hash = ""; // station, zoom and product now live in the permalink
  u.searchParams.set("site", state.site.id);
  u.searchParams.set("prod", state.product);
  u.searchParams.set("zoom", String(state.zoom));
  history.replaceState(null, "", u);
}

function showTime() {
  const t = state.times[state.frame];
  const total = state.times.length;
  const age = t ? Math.floor((Date.now() - t) / 60000) : 0;
  const stale = age >= 15 ? "Stale " + t.toLocaleDateString() + " (" + age + " min ago) " : "";
  el("time").textContent = t
    ? `${stale}${t.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })} · ${state.frame + 1}/${total}`
    : state.loading
      ? "Loading…"
      : "No scans available";
}

// --- Data -------------------------------------------------------------------------------------

// The Level 3 site id: CONUS ICAO ids drop their leading K (KTLX -> TLX), everything else is
// already three or four characters the bucket uses verbatim.
const l3Site = (id) => (id.length === 4 && id.startsWith("K") ? id.slice(1) : id);

const pad = (n) => String(n).padStart(2, "0");
const dayPrefix = (d) => `${d.getUTCFullYear()}_${pad(d.getUTCMonth() + 1)}_${pad(d.getUTCDate())}`;

// Keys look like TLX_N0B_2026_08_27_18_30_40, in UTC.
function keyTime(key) {
  const m = key.match(/_(\d{4})_(\d\d)_(\d\d)_(\d\d)_(\d\d)_(\d\d)$/);
  if (!m) return null;
  const [, y, mo, d, hh, mm, ss] = m;
  return new Date(Date.UTC(+y, +mo - 1, +d, +hh, +mm, +ss));
}

async function listKeys() {
  const prod = state.product === "vel" ? "N0G" : "N0B";
  const site = l3Site(state.site.id);
  const now = new Date();
  const keys = [];
  // Today first, then yesterday — a site that just rolled past midnight UTC still has a loop.
  for (const d of [now, new Date(now - 864e5)]) {
    const prefix = `${site}_${prod}_${dayPrefix(d)}`;
    // start-after trims a full day of keys (a super-res product scans every couple of minutes)
    // down to the recent ones, which is all a six-frame loop can use.
    const after = new Date(d.getTime() - 3 * 3600e3);
    const start = `${site}_${prod}_${dayPrefix(after)}_${pad(after.getUTCHours())}`;
    const url = `${S3}/?list-type=2&prefix=${prefix}&start-after=${start}`;
    const res = await fetch(url).catch(() => null);
    if (!res || !res.ok) continue;
    const xml = await res.text();
    for (const m of xml.matchAll(/<Key>([^<]+)<\/Key>/g)) keys.push(m[1]);
    if (keys.length >= FRAMES) break;
  }
  return keys.sort().slice(-FRAMES);
}

let loopRequest = 0;

async function loadLoop(sourceChanged = false) {
  if (state.loading && !sourceChanged) return;
  const request = ++loopRequest;
  if (sourceChanged) {
    stopPlaybackTimer();
    held.clear();
    viewer.clear_frames();
    state.frame = 0;
    state.times = [];
    state.keys = [];
    ctx?.clearRect(0, 0, ctx.canvas.width, ctx.canvas.height);
  }
  state.loading = true;
  showTime();
  try {
    const keys = await listKeys();
    if (request !== loopRequest || keys.length === 0) return;

    // An ordinary refresh just appends new scans. Keep the decoded, painted frames in the
    // viewer so the old loop can play while the next scan is downloading.
    const previous = state.keys;
    const newest = previous.length && keyTime(previous.at(-1));
    if (newest && keyTime(keys.at(-1)) < newest) return;
    const first = previous.indexOf(keys[0]);
    const suffix = first < 0 ? [] : previous.slice(first);
    const keep = suffix.every((key, i) => key === keys[i]) ? suffix.length : 0;
    if (keep === keys.length && first === 0) return;
    const loaded = keys.slice(0, keep);
    const downloads = keys.slice(keep).map((key) =>
      held.has(key) ? Promise.resolve(held.get(key)) : fetch(`${S3}/${key}`)
        .then((response) => response.ok ? response.arrayBuffer() : null)
        .then((buffer) => buffer && new Uint8Array(buffer))
        .catch(() => null)
    );
    for (const [i, download] of downloads.entries()) {
      const bytes = await download;
      if (request !== loopRequest) return;
      if (!bytes || !viewer.add_frame(bytes)) continue;
      const key = keys[keep + i];
      loaded.push(key);
      held.set(key, bytes);
      if (previous.length === 0 && loaded.length === 1 && ctx) {
        state.frame = 0;
        state.times = [keyTime(key)];
        viewer.render(ctx, 0);
        showTime();
      }
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    if (request !== loopRequest || loaded.length === 0) return;
    // The newest download may have failed even when the listing was current.
    if (newest && keyTime(loaded.at(-1)) < newest) {
      viewer.trim_frames(0);
      for (const key of previous) viewer.add_frame(held.get(key));
      for (const key of held.keys()) if (!previous.includes(key)) held.delete(key);
      return;
    }
    const shown = previous[state.frame];
    viewer.trim_frames(loaded.length);
    state.keys = loaded;
    state.times = loaded.map(keyTime);
    const retained = loaded.indexOf(shown);
    state.frame = retained >= 0 && !(hero && !state.playing) ? retained : loaded.length - 1;
    for (const key of held.keys()) {
      if (!loaded.includes(key)) held.delete(key);
    }
    if (ctx) viewer.render(ctx, state.frame);
    schedulePlayback();
  } finally {
    if (request === loopRequest) {
      state.loading = false;
      showTime();
    }
  }
}

// --- Warnings ---------------------------------------------------------------------------------

// One national query, filtered here. A per-site point query would only return warnings covering
// the radar itself and miss every one in the corner of the view, which is most of them.
const WARN_PAINT = {
  "Flash Flood Warning": { color: "#49ae42", width: 5, order: 1 },
  "Severe Thunderstorm Warning": { color: "#efc332", width: 5, order: 2 },
  "Tornado Warning": { color: "#e00002", width: 9, order: 3, fill: "#e000020f" },
};
const EVENTS = Object.keys(WARN_PAINT);
const ALERTS = "/proxy/api.weather.gov/alerts/active?status=actual&event=" + encodeURIComponent(EVENTS.join(","));
const BACKUP = "/proxy/mapservices.weather.noaa.gov/eventdriven/rest/services/WWA/watch_warn_adv/MapServer/0/query?" +
  new URLSearchParams({
    where: `prod_type IN ('${EVENTS.join("','")}')`, f: "geojson", geometryPrecision: 4,
    outFields: "prod_type,cap_id,issuance,expiration,ends,idp_filedate",
  });
const EMERGENCY_PAINT = { color: "#ff2fe1", width: 10, order: 4, divider: 2 };
const OTHER_WARN_PAINT = { color: "#ffffff", width: 3, order: 0 };
const WARNING_INK = "#070e15";

function viewBounds() {
  const c = el("radar");
  const z = state.zoom;
  const w = worldPx(z);
  const left = lonToX(state.site.lon, z) - c.width / 2;
  const top = latToY(state.site.lat, z) - c.height / 2;
  const lat = (y) => (Math.atan(Math.sinh(Math.PI * (1 - (2 * y) / w))) * 180) / Math.PI;
  return {
    west: (left / w) * 360 - 180,
    east: ((left + c.width) / w) * 360 - 180,
    north: lat(top),
    south: lat(top + c.height),
  };
}

let warningRequest = 0;
let warningFeed = [];
let warningChecked = 0;
let warningFailed = false;
let warningBackup = false;

// Clip each edge to the viewport. A polygon with no crossing edges may still
// surround the entire view, in which case the center's even-odd parity decides.
function visiblePolygon(poly, b) {
  const cx = (b.west + b.east) / 2, cy = (b.south + b.north) / 2;
  let inside = false;
  for (const ring of poly) {
    for (let i = 1; i < ring.length; i++) {
      const [x, y] = ring[i - 1], [u, v] = ring[i];
      if ((y > cy) !== (v > cy) && cx < x + (u - x) * (cy - y) / (v - y)) inside = !inside;
      if (Math.max(x,u) < b.west || Math.min(x,u) > b.east ||
          Math.max(y,v) < b.south || Math.min(y,v) > b.north) continue;
      if (x === u || y === v) return true;
      const a = (b.west - x) / (u - x), d = (b.east - x) / (u - x);
      const e = (b.south - y) / (v - y), f = (b.north - y) / (v - y);
      if (Math.max(0, Math.min(a,d), Math.min(e,f)) <= Math.min(1, Math.max(a,d), Math.max(e,f))) return true;
    }
  }
  return inside;
}

async function fetchWarnings(backup) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 8000);
  try {
    const r = await fetch(backup ? BACKUP : ALERTS, { signal: controller.signal });
    if (!r.ok) return null;
    const data = await r.json();
    if (!Array.isArray(data?.features)) return null;
    const now = Date.now();
    const fresh = ms => ms >= now - 15 * 60000 && ms <= now + 5 * 60000;
    if (!backup && data.updated && !fresh(Date.parse(data.updated))) return null;
    const feed = [];
    for (const { geometry: g, properties: p } of data.features) {
      if (!g || !p || p.messageType === "Cancel") continue;
      const event = backup ? p.prod_type : p.event;
      if (backup && (!p.cap_id || !EVENTS.includes(event) || !fresh(p.idp_filedate) ||
          !(Date.parse(p.issuance) <= now))) continue;
      const polygons = g.type === "MultiPolygon" ? g.coordinates : g.type === "Polygon" ? [g.coordinates] : [];
      if (!polygons.length) continue;
      const deadlines = [p.ends, backup ? p.expiration : p.expires].map(Date.parse).filter(Number.isFinite);
      if (backup && !deadlines.length) continue;
      const expires = deadlines.length ? Math.min(...deadlines) : now + 2 * WARN_MS;
      if (expires <= now) continue;
      const emergency = [p.headline, p.description].some((text) => /TORNADO EMERGENCY|FLASH FLOOD EMERGENCY/i.test(text ?? ""));
      feed.push({ event, expires, polygons,
        paint: emergency ? EMERGENCY_PAINT : WARN_PAINT[event] ?? OTHER_WARN_PAINT });
    }
    // A filtered CAP response can legitimately be empty. An empty backup cannot verify coverage.
    return backup && !feed.length ? null : feed;
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

async function loadWarnings() {
  const request = ++warningRequest;
  const primary = await fetchWarnings(false);
  if (request !== warningRequest) return;
  const feed = primary ?? await fetchWarnings(true);
  if (request !== warningRequest) return;
  warningFailed = !feed;
  if (feed) {
    warningChecked = Date.now();
    warningBackup = !primary;
    warningFeed = feed;
  }
  drawWarnings();
}

function drawWarnings() {
  const bounds = viewBounds();
  const now = Date.now();
  warningFeed = warningFeed.filter(w => w.expires > now);
  state.warnings = warningFeed.map(w => ({
    ...w, rings: w.polygons.filter(poly => visiblePolygon(poly, bounds)).flat(),
  })).filter(w => w.rings.length).sort((a, b) => a.paint.order - b.paint.order);
  const c = el("warn");
  const g = c.getContext("2d");
  g.clearRect(0, 0, c.width, c.height);
  const z = state.zoom;
  const left = lonToX(state.site.lon, z) - c.width / 2;
  const top = latToY(state.site.lat, z) - c.height / 2;
  const scale = Math.max(0.6, Math.min(1, Math.min(c.width, c.height) / 520));
  g.lineJoin = "round";
  for (const wrn of state.warnings) {
    const { color, width, fill, divider } = wrn.paint;
    g.beginPath();
    for (const ring of wrn.rings) {
      ring.forEach(([lon, lat], i) => {
        const x = lonToX(lon, z) - left;
        const y = latToY(lat, z) - top;
        if (i === 0) g.moveTo(x, y);
        else g.lineTo(x, y);
      });
      g.closePath();
    }
    if (fill) {
      g.fillStyle = fill;
      g.fill("evenodd");
    }
    g.strokeStyle = WARNING_INK;
    g.lineWidth = (width + 2) * scale;
    g.stroke();
    g.strokeStyle = color;
    g.lineWidth = width * scale;
    g.stroke();
    if (divider) {
      g.strokeStyle = WARNING_INK;
      g.lineWidth = divider * scale;
      g.stroke();
    }
  }
  const counts = new Map();
  for (const wrn of state.warnings) counts.set(wrn.event, (counts.get(wrn.event) ?? 0) + 1);
  const labels = [...counts].flatMap(([event, n], i) => {
    const count = document.createElement("b");
    count.style.color = WARN_PAINT[event]?.color ?? "#fff";
    count.textContent = n;
    return [document.createTextNode(i ? " · " : ""), count, document.createTextNode(` ${event.replace(" Warning", "")}`)];
  });
  if (warningFailed || now - warningChecked > 2 * WARN_MS) {
    labels.unshift(document.createTextNode(warningChecked ? "Warnings stale " : "Warnings unavailable "));
  } else if (warningBackup) {
    labels.unshift(document.createTextNode("NOAA backup · Limited coverage "));
  }
  el("warns").replaceChildren(...labels);
}

// --- The loop ---------------------------------------------------------------------------------

let playbackTimer = null;
function stopPlaybackTimer() {
  clearTimeout(playbackTimer);
  playbackTimer = null;
}

function schedulePlayback(start = performance.now()) {
  stopPlaybackTimer();
  const total = state.keys.length;
  if (!state.playing || total < 2 || !ctx || document.hidden) return;
  const interval = state.frame === total - 1 ? DWELL_MS : FRAME_MS;
  const due = start + interval;
  playbackTimer = setTimeout(() => {
    playbackTimer = null;
    if (document.hidden || !state.playing) return;
    state.frame = (state.frame + 1) % total;
    viewer.render(ctx, state.frame);
    showTime();
    const now = performance.now();
    schedulePlayback(now - due <= 32 ? due : now);
  }, Math.max(0, due - performance.now()));
}

// Full screen on the whole document element, so the toolbar comes along — a radar with no site
// picker and no timestamp is a screensaver.
function toggleFullscreen() {
  el("full").blur(); // otherwise the button keeps focus and eats the next space bar
  if (document.fullscreenElement) document.exitFullscreen();
  else document.documentElement.requestFullscreen().catch((e) => console.warn("fullscreen:", e));
}

// --- Boot -------------------------------------------------------------------------------------

const haversine = (a, b) => {
  const r = (d) => (d * Math.PI) / 180;
  const dLat = r(b.lat - a.lat);
  const dLon = r(b.lon - a.lon);
  const s =
    Math.sin(dLat / 2) ** 2 + Math.cos(r(a.lat)) * Math.cos(r(b.lat)) * Math.sin(dLon / 2) ** 2;
  return 12742 * Math.asin(Math.sqrt(s));
};

// HookEcho's homepage and station pages link to /#goto=SITE,lon,lat,zoom[,product].
// Keep coordinates in the fragment and never silently substitute live scans for an archive.
function readFamilyHubLink(sites) {
  if (params.has("bulletin") || params.has("obs-output")) return false;
  if (!location.hash) return true;
  const target = new URLSearchParams(location.hash.slice(1)).get("goto");
  if (!target) return false;
  const fields = target.split(",").map(value => value.trim());
  const site = fields[0].toUpperCase();
  if (!sites.some(s => s.id === site)) return false;
  if (fields.length !== 1 && fields.length !== 4 &&
      !(fields.length === 5 && /^(REF|VEL)$/i.test(fields[4]))) return false;
  params.set("site", site);
  state.zoom = clampZoom(Number(fields[3]) || 8);
  state.product = fields[4]?.toUpperCase() === "VEL" ? "vel" : "ref";
  return true;
}

function showViewerChoice() {
  const full = new URL("/", location.origin);
  full.search = location.search;
  full.searchParams.set("full", "1");
  full.hash = location.hash;
  el("open-full").href = full.href;
  el("viewer-choice").hidden = false;
  el("bar").hidden = true;
  el("map").hidden = true;
}

async function pickSite(sites) {
  const wanted = (params.get("site") || "").toUpperCase();
  const named = sites.find((s) => s.id === wanted);
  if (named) return named;
  // The edge already knows roughly where the visitor is; /geo.json is [lon, lat] or null.
  const geo = await fetch("/geo.json")
    .then((r) => r.json())
    .catch(() => null);
  if (Array.isArray(geo)) {
    const me = { lat: geo[1], lon: geo[0] };
    return sites.reduce((best, s) => (haversine(me, s) < haversine(me, best) ? s : best));
  }
  return sites.find((s) => s.id === "KTLX") || sites[0];
}

function fillPicker(sites) {
  const sel = el("site");
  const byState = new Map();
  for (const s of sites) {
    if (!byState.has(s.state)) byState.set(s.state, []);
    byState.get(s.state).push(s);
  }
  for (const [st, list] of [...byState].sort((a, b) => a[0].localeCompare(b[0]))) {
    const group = document.createElement("optgroup");
    group.label = st;
    for (const s of list.sort((a, b) => a.city.localeCompare(b.city))) {
      const opt = new Option(`${s.city} (${s.id})`, s.id);
      group.append(opt);
    }
    sel.append(group);
  }
}

async function main() {
  const sites = await fetch("./sites.json").then((r) => r.json());
  if (familyHub && !readFamilyHubLink(sites)) {
    showViewerChoice();
    return;
  }
  allSites = sites;
  fillPicker(sites);

  const glue = await import(globalThis.__liteGlue);
  await glue.default();
  viewer = new glue.Viewer();
  viewer.set_product(state.product);

  if (hero) {
    document.body.classList.add("hero");
    // Reduced motion still gets live radar, just not an animating one: the newest scan holds.
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) state.playing = false;
  }

  if (!hero) {
    const dock = el("dock");
    const tall = matchMedia("(orientation: portrait)");
    const key = () => "hookecho-lite-dock-v1-" + (tall.matches ? "portrait" : "landscape");
    const position = (bottom) => {
      document.body.classList.toggle("bottom-dock", bottom);
      dock.textContent = bottom ? "↑" : "↓";
      dock.title = bottom ? "Move toolbar to top" : "Move toolbar to bottom";
      dock.setAttribute("aria-label", dock.title);
    };
    const restore = () => {
      try { position(localStorage.getItem(key()) === "bottom"); }
      catch { position(false); }
    };
    restore();
    tall.addEventListener?.("change", restore);
    dock.addEventListener("click", () => {
      const bottom = !document.body.classList.contains("bottom-dock");
      position(bottom);
      try { localStorage.setItem(key(), bottom ? "bottom" : "top"); }
      catch { /* Session only */ }
    });
  }
  state.site = await pickSite(sites);
  el("site").value = state.site.id;
  for (const p of ["ref", "vel"]) el(p).setAttribute("aria-pressed", String(state.product === p));
  applyView();
  permalink();
  // Expanding the homepage iframe can resize it even while the first scans load.
  let resizePending = false;
  addEventListener("resize", () => {
    if (resizePending) return;
    resizePending = true;
    requestAnimationFrame(() => {
      resizePending = false;
      if (applyView() && ctx) viewer.render(ctx, state.frame);
    });
  });
  // Enable the radar controls even when the alert service takes too long to answer.
  loadWarnings();
  await loadLoop();

  if (hero) {
    // No chrome to wire up, and the wheel and keyboard belong to the page around the iframe.
    heroRefreshers();
    return;
  }

  el("site").addEventListener("change", (e) => goToSite(sites.find((s) => s.id === e.target.value)));
  el("in").addEventListener("click", () => setZoom(state.zoom + 1));
  el("out").addEventListener("click", () => setZoom(state.zoom - 1));
  // The wheel zooms, which is what anyone who has used a map expects. Passive: false because the
  // point is to stop the page scrolling underneath it.
  el("map").addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      setZoom(state.zoom + (e.deltaY < 0 ? 1 : -1));
    },
    { passive: false },
  );
  addEventListener("keydown", (e) => {
    // Not while the site picker has focus: typing there jumps to a state, and stealing the keys
    // would break it.
    if (/^(INPUT|SELECT|TEXTAREA)$/.test(e.target.tagName)) return;
    if (e.key === "+" || e.key === "=") setZoom(state.zoom + 1);
    if (e.key === "-") setZoom(state.zoom - 1);
    if (e.key === "f") toggleFullscreen();
  });
  el("full").addEventListener("click", toggleFullscreen);
  document.addEventListener("fullscreenchange", () => {
    const on = !!document.fullscreenElement;
    el("full").textContent = on ? "Exit full screen" : "Full screen";
    el("full").setAttribute("aria-pressed", String(on));
    // The element resized, and on some browsers no resize event follows.
    if (applyView() && ctx) viewer.render(ctx, state.frame);
  });
  for (const p of ["ref", "vel"]) {
    el(p).addEventListener("click", async () => {
      if (state.product === p) return;
      state.product = p;
      for (const q of ["ref", "vel"]) el(q).setAttribute("aria-pressed", String(q === p));
      viewer.set_product(p); // clears the frames: they are one product's data levels
      permalink();
      await loadLoop(true);
    });
  }
  el("play").addEventListener("click", () => {
    state.playing = !state.playing;
    schedulePlayback();
    el("play").textContent = state.playing ? "Pause" : "Play";
    el("play").setAttribute("aria-pressed", String(state.playing));
  });

  heroRefreshers();
}

// A hidden tab is a tab nobody is watching: stop asking S3 for scans, and catch up on return.
function heroRefreshers() {
  setInterval(() => {
    if (document.hidden) return;
    showTime();
    if (warningFeed.some(w => w.expires <= Date.now()) ||
        (warningChecked && Date.now() - warningChecked > 2 * WARN_MS && !warningFailed)) {
      if (Date.now() - warningChecked > 2 * WARN_MS) warningFailed = true;
      drawWarnings();
    }
  }, 10000);
  setInterval(() => {
    if (document.visibilityState === "visible") loadLoop();
  }, REFRESH_MS);
  setInterval(() => {
    if (document.visibilityState === "visible") loadWarnings();
  }, WARN_MS);
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      stopPlaybackTimer();
      return;
    }
    drawWarnings();
    schedulePlayback();
    loadLoop();
    loadWarnings();
  });
}

main().catch((e) => {
  el("time").textContent = "Failed to start: " + e;
  console.error(e);
});
