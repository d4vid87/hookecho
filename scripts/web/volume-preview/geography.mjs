const rad = Math.PI / 180;
export function projection(meta) {
  const p = meta.lat * rad;
  return ([lon, lat]) => {
    const d = (lon - meta.lon) * rad,
      q = lat * rad;
    const x = Math.sin(d) * Math.cos(q),
      y = Math.cos(p) * Math.sin(q) - Math.sin(p) * Math.cos(q) * Math.cos(d);
    const r = Math.hypot(x, y),
      k = r
        ? (6371 * Math.atan2(r, Math.sin(p) * Math.sin(q) + Math.cos(p) * Math.cos(q) * Math.cos(d))) / r
        : 0;
    return [x * k - meta.center[0], y * k - meta.center[1]];
  };
}
export function cells(csv, site, end, local) {
  const rows = [];
  for (const line of csv.trim().split(/\r?\n/)) {
    const a = line.split(','),
      s = a[0];
    if (a.length !== 18 || a[2] !== site.slice(1) || !/^\d{12}$/.test(s) || !/^\w{2}$/.test(a[1])) continue;
    const time = Date.UTC(+s.slice(0, 4), +s.slice(4, 6) - 1, +s.slice(6, 8), +s.slice(8, 10), +s.slice(10));
    if (time > end || end - time > 3600000) continue;
    const val = (i, max, min = 0) => (a[i].trim() && +a[i] >= min && +a[i] <= max ? +a[i] : null);
    const lat = val(16, 90, -90),
      lon = val(17, 180, -180);
    if (lat === null || lon === null) continue;
    const xy = local([lon, lat]),
      speed = val(15, 200),
      dir = val(14, 360);
    const toward = speed && dir !== null ? (dir + 180) % 360 : null;
    rows.push({
      time,
      id: a[1],
      lat,
      lon,
      xy,
      speed,
      toward,
      dbz: val(11, 100),
      hail: val(9, 10, 0.1),
      vil: val(10, 255),
      top: val(13, 100),
    });
  }
  return rows.sort((a, b) => a.time - b.time);
}
export function warningLines(features, ms, local) {
  const lines = [];
  for (const { properties: p, geometry: g } of features) {
    if (
      p.significance !== 'W' ||
      ['CAN', 'UPG', 'EXP'].includes(p.status) ||
      !(Date.parse(p.polygon_begin) <= ms && ms < Date.parse(p.polygon_end))
    )
      continue;
    for (const ring of g?.type === 'Polygon'
      ? g.coordinates
      : g?.type === 'MultiPolygon'
        ? g.coordinates.flat()
        : []) {
      const pts = ring.map(local);
      if (![0, 1].some((j) => pts.every((a) => a[j] > 40) || pts.every((a) => a[j] < -40)))
        lines.push({ pts, type: p.phenomena });
    }
  }
  return lines;
}
const iem = '/proxy/mesonet.agron.iastate.edu/';
const utc = (t) => new Date(t).toISOString().slice(0, 19) + 'Z';
// A failed layer is cached with its scan. Retry transient gateway failures
// once for the two time-specific reports, without multiplying tile requests.
export const getBulletin = (url) => get(url, true);
async function get(url, retry = false) {
  const signal = AbortSignal.timeout(30000);
  let res = await fetch(url, { signal });
  if (retry && [502, 503, 504].includes(res.status) && !res.headers.has('Retry-After')) {
    await new Promise((resolve) => setTimeout(resolve, 750));
    res = await fetch(url, { signal });
  }
  if (!res.ok) throw Error('Layer unavailable');
  return res;
}
const scans = new Map();
let base;
export function loadGeography(state, meta, refresh) {
  const key = [meta.station, ...meta.center, meta.span].join(),
    local = projection(meta);
  const id = key + meta.object;
  if (state.geo?.id === id) return;
  if (!scans.has(id)) {
    const end = Date.parse(meta.object.replace(/^....(....)(..)(..)_(..)(..).*$/, '$1-$2-$3T$4:$5:00Z'));
    if (!Number.isFinite(end)) return;
    const geo = {
      id,
      end,
      site: meta.center.map((v) => -v),
      status: { map: 'Loading', warnings: 'Loading', tracks: 'Loading' },
    };
    scans.set(id, geo);
    if (scans.size > 8) scans.delete(scans.keys().next().value);
    const job = (key, promise) =>
      promise
        .then((value) => {
          geo[key] = value;
          geo.status[key] = 'Ready';
        })
        .catch(() => {
          geo.status[key] = 'Unavailable';
        })
        .finally(() => {
          if (state.geo === geo) refresh();
        });
    if (base?.key !== key) {
      base = { key, request: import('./tiles.mjs').then((m) => m.streets(meta, local, get)) };
      base.request.catch(() => {
        if (base?.key === key) base = null;
      });
    }
    job('map', base.request);
    job(
      'warnings',
      getBulletin(iem + 'geojson/sbw.py?ts=' + utc(meta.completeMs))
        .then((r) => r.json())
        .then((j) => warningLines(j.features, meta.completeMs, local)),
    );
    job(
      'tracks',
      getBulletin(
        iem +
          'cgi-bin/request/gis/nexrad_storm_attrs.py?fmt=csv&radar=' +
          meta.station.slice(1) +
          '&sts=' +
          utc(end - 3600000) +
          '&ets=' +
          utc(end + 60000),
      )
        .then((r) => r.text())
        .then((csv) => {
          if (!csv.startsWith('VALID,STORM_ID,')) throw Error('No bulletin');
          geo.rows = cells(csv, meta.station, end, local);
          return geo.rows
            .filter((row) => row.time === end && row.xy.every((v) => Math.abs(v) <= (meta.span ?? 80) / 2))
            .sort((a, b) => Math.hypot(...a.xy) - Math.hypot(...b.xy));
        }),
    );
  }
  state.geo = scans.get(id);
  refresh();
}
export function paintGeography(ctx, cam, { geo, overlays: on, data, focusCell, ground }, width, height) {
  if (!geo) return;
  const path = (pts) => pts.forEach((pt, i) => ctx[i ? 'lineTo' : 'moveTo'](...cam.project(...pt)));
  ctx.save();
  ctx.beginPath();
  path([
    [-40, -40],
    [40, -40],
    [40, 40],
    [-40, 40],
  ]);
  ctx.clip();
  for (const [key, weight, toggle] of [
    ['secondary', 0.5, 'roads'],
    ['primary', 0.75, 'roads'],
    ['motorway', 1, 'roads'],
    ['interstate', 1.25, 'roads'],
    ['county', 0.65, 'borders'],
    ['stateLine', 1, 'borders'],
  ]) {
    if (!on[toggle] || !geo.map) continue;
    ctx.beginPath();
    ctx.setLineDash(toggle === 'roads' ? [] : [5, 4]);
    ctx.lineWidth = weight;
    ctx.strokeStyle = ground[key];
    for (const line of geo.map[key]) path(line);
    ctx.stroke();
  }
  ctx.setLineDash([]);
  if (on.warnings)
    for (const w of geo.warnings ?? []) {
      ctx.beginPath();
      path(w.pts);
      ctx.closePath();
      ctx.lineWidth = 2;
      ctx.strokeStyle = { TO: '#ff4848', SV: '#ffdc41', FF: '#68ff77' }[w.type] ?? '#ffffff';
      ctx.stroke();
    }
  const occupied = [];
  function label(point, text, color, force = false, halo = '#000') {
    const [x, y] = cam.project(...point);
    if (x < 14 || x > width - 14 || y < 18 || y > height - 8) return;
    if (!force && occupied.some(([a, b]) => Math.abs(a - x) < 90 && Math.abs(b - y) < 21)) return;
    occupied.push([x, y]);
    ctx.font = '600 11px Inter,sans-serif';
    ctx.textAlign = 'center';
    ctx.strokeStyle = halo;
    ctx.lineWidth = 3;
    ctx.lineJoin = 'round';
    ctx.strokeText(text, x, y - 6);
    ctx.fillStyle = color;
    ctx.fillText(text, x, y - 6);
  }
  if (on.radarSite) {
    const k = geo.site.some((v) => Math.abs(v) > 40) ? Math.max(...geo.site.map((v) => Math.abs(v) / 30)) : 1;
    const pos = geo.site.map((v) => v / k);
    const [x, y] = cam.project(...pos);
    ctx.save();
    ctx.translate(x, y);
    ctx.strokeStyle = '#39ff14';
    ctx.lineWidth = 2;
    ctx.beginPath();
    if (k > 1) {
      const [a, b] = cam.project(0, 0);
      ctx.rotate(Math.atan2(y - b, x - a));
      ctx.moveTo(-5, -4);
      ctx.lineTo(2, 0);
      ctx.lineTo(-5, 4);
    } else ctx.arc(0, 0, 4, 0, 7);
    ctx.stroke();
    ctx.restore();
    label(pos, data.meta.station + (k > 1 ? ' · out' : ''), '#8dff70');
  }
  if (on.tracks)
    for (const row of geo.tracks ?? []) {
      const [x, y] = cam.project(...row.xy);
      const active = row.id === focusCell;
      ctx.fillStyle = ctx.strokeStyle = active ? '#39ff14' : '#ffe875';
      ctx.lineWidth = active ? 2.5 : 1.5;
      ctx.beginPath();
      ctx.arc(x, y, 3, 0, 7);
      ctx.fill();
      if (row.toward !== null) {
        const angle = row.toward * rad,
          d = (row.speed * 1.852) / 4;
        const [a, b] = cam.project(row.xy[0] + d * Math.sin(angle), row.xy[1] + d * Math.cos(angle));
        ctx.beginPath();
        ctx.moveTo(x, y);
        ctx.lineTo(a, b);
        ctx.setLineDash([5, 3]);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.save();
        ctx.translate(a, b);
        ctx.rotate(Math.atan2(b - y, a - x));
        ctx.beginPath();
        ctx.moveTo(0, 0);
        ctx.lineTo(-7, 4);
        ctx.lineTo(-7, -4);
        ctx.fill();
        ctx.restore();
      }
      label(row.xy, row.id, ctx.fillStyle, active);
    }
  if (on.towns)
    for (const p of geo.map?.towns ?? []) {
      if (occupied.length >= Math.max(5, Math.min(32, (width * height) / 27000))) break;
      label(p.xy, p.name, ground.label, false, ground.halo);
    }
  ctx.restore();
}
