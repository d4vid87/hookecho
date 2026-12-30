import { VectorTile, Pbf } from '../../web/vendor/broadcast-tiles.js';
import { colors, render } from '../web/volume-preview/render.mjs';
import { decode, visibleCells, products } from '../web/volume-preview/data.mjs';
import { coords, point, D, rings, precip } from './model.mjs';
export const W = 1280,
  H = 720;
export function surface() {
  const c = document.createElement('canvas');
  c.width = W;
  c.height = H;
  return c;
}
export function text(c, str, x, y, size, color = '#fff', weight = 600, align = 'left', width = W) {
  c.font = weight + ' ' + size + 'px Inter, sans-serif';
  c.fillStyle = color;
  c.textAlign = align;
  c.fillText(str, x, y, width);
}
function memo(limit, reusable = () => true) {
  const map = new Map();
  return (key, fn) => {
    if (map.has(key)) return map.get(key);
    if (map.size >= limit) map.delete(map.keys().next().value);
    const discard = () => {
      if (map.get(key) === task) map.delete(key);
    };
    const task = fn().then(
      (result) => {
        if (!reusable(result)) discard();
        return result;
      },
      (error) => {
        discard();
        throw error;
      },
    );
    map.set(key, task);
    return task;
  };
}
const fields = memo(14),
  tile = memo(80);
export async function get(path, options) {
  const r = await fetch(path, options);
  if (!r.ok) throw Error(await r.text());
  return r;
}
export async function field(s, p = s.product) {
  if (p === 'SPC') {
    const json = await (await get('/outlook')).json(),
      m = json.features[0]?.properties;
    if (!(Date.parse(m?.VALID_ISO) <= Date.now() && Date.parse(m?.EXPIRE_ISO) > Date.now()))
      throw Error('Outlook not valid now');
    return { p, json, time: Date.parse(m.ISSUE_ISO), expiry: Date.parse(m.EXPIRE_ISO) };
  }
  const key = new URLSearchParams({
    object: s.object,
    product: p,
    tilt: s.tilt,
    ...(p === 'VOLUME' ? { lon: s.lon, lat: s.lat } : {}),
  });
  return fields(
    key.toString() +
      (['TYPE', 'HAIL', 'ROT', 'MOSAIC'].includes(p) ? Math.floor(Date.now() / 60000) : ''),
    async () => {
      const data = new Uint8Array(await (await get('/data?' + key)).arrayBuffer()),
        idx = data.indexOf(10);
      const { meta, size } = JSON.parse(new TextDecoder().decode(data.subarray(0, idx)));
      const raw = data.slice(idx + 1);
      if (size !== raw.length) throw Error('Incomplete radar data');
      if (p === 'VOLUME') return { p, time: meta.last, data: decode(meta, raw.buffer) };
      return { p, ...meta, raw: meta.nx ? new Float32Array(raw.buffer) : raw };
    },
  );
}
const categories = { Rain: '#42d46d', Snow: '#80bdff', Convective: '#ffc442', Hail: '#f073ec' };
function scale(p, alt) {
  if (p === 'TYPE')
    return {
      name: 'Precipitation flag',
      unit: '',
      categories,
      lookup: (v) => categories[precip(v)],
    };
  if (p === 'SPC')
    return {
      name: 'Day 1 • SPC outlook',
      unit: '',
      categories: {
        TSTM: '#c1e9c1',
        MRGL: '#66a366',
        SLGT: '#ffe066',
        ENH: '#ff9944',
        MDT: '#ff4949',
        HIGH: '#ee77cc',
      },
    };
  if (['HAIL', 'ROT'].includes(p)) {
    const hail = p === 'HAIL',
      hi = hail ? 75 : 0.02;
    return {
      name: hail ? '30 min • MESH estimate' : '30 min • Rotation track',
      unit: hail ? 'mm' : 's⁻¹',
      ticks: [0, hi],
      lookup: (v) => (v > hi * 0.05 ? 'rgb(' + colors('ref')(15 + (55 * v) / hi) + ')' : null),
    };
  }
  const code = ['MOSAIC', 'VOLUME'].includes(p) ? 'ref' : p.toLowerCase(),
    f = colors(code, alt);
  return {
    ...products[code],
    lookup: (v) => (code === 'ref' && v < 15 ? null : 'rgb(' + f(v) + ')'),
  };
}
export function descriptor(f, s) {
  const key = scale(f.p, s.alt);
  return {
    ...key,
    name:
      {
        MOSAIC: 'Composite radar',
        VOLUME: s.view === 'slice' ? 'Vertical slice' : s.iso ? 'Isosurface' : 'Storm volume',
      }[f.p] || key.name,
  };
}
export function projection(s) {
  const [cx, cy] = point(s.lon, s.lat, s.z);
  const ox = cx - W / 2,
    oy = cy - H / 2;
  return {
    ox,
    oy,
    screen: ([lon, lat]) => {
      const [x, y] = point(lon, lat, s.z);
      return [x - ox, y - oy];
    },
    geo: (x, y) => coords(x + ox, y + oy, s.z),
  };
}
function sample(f, lon, lat) {
  if (f.nx) {
    const i = Math.floor(((lon - f.west) * f.nx) / (f.east - f.west)),
      j = Math.floor(((f.north - lat) * f.ny) / (f.north - f.south));
    return i < 0 || i >= f.nx || j < 0 || j >= f.ny ? NaN : f.raw[j * f.nx + i];
  }
  const a = f.lat * D,
    b = lat * D,
    d = (lon - f.lon) * D;
  const x = Math.cos(b) * Math.sin(d),
    y = Math.cos(a) * Math.sin(b) - Math.sin(a) * Math.cos(b) * Math.cos(d);
  const theta =
    0.75 *
    Math.atan2(
      Math.sqrt(x * x + y * y),
      Math.sin(a) * Math.sin(b) + Math.cos(a) * Math.cos(b) * Math.cos(d),
    );
  const range = (((6371 * 4) / 3) * Math.sin(theta)) / Math.cos(theta + f.elev * D);
  const g = Math.floor((range - f.offset) / f.step);
  const az = Math.floor(((Math.atan2(x, y) / (2 * Math.PI) + 1) % 1) * f.az);
  return g < 0 || g >= f.gates ? 0 : f.raw[az * f.gates + g];
}
const value = (f, i) => (f.nx ? i : i > 1 ? f.lo + ((i - 2) * (f.hi - f.lo)) / 253 : NaN);
export function probe(f, xy) {
  if (!f.raw) return '';
  const v = value(f, sample(f, ...xy)),
    k = scale(f.p);
  if (!Number.isFinite(v) || (v <= -99 && f.nx)) return 'No return';
  return f.p === 'TYPE'
    ? precip(v) || 'Unclassified'
    : v.toFixed(f.p === 'ROT' ? 4 : (k.digits ?? 1)) + ' ' + k.unit;
}
function path(c, pts, project) {
  c.beginPath();
  for (const xy of pts) c.lineTo(...project(xy));
}
function weather(c, f, s, proj) {
  if (f.json) {
    for (const feature of f.json.features) {
      c.fillStyle = feature.properties.fill;
      c.strokeStyle = feature.properties.stroke;
      for (const pts of rings(feature)) {
        path(c, pts, proj.screen);
        c.globalAlpha = 0.55;
        c.fill();
        c.globalAlpha = 1;
        c.stroke();
      }
    }
    return;
  }
  const ramp = scale(f.p, s.alt),
    raster = surface(),
    rc = raster.getContext('2d'),
    image = rc.createImageData(W, H),
    pixels = new Uint32Array(image.data.buffer);
  const palette = new Map();
  const xs = Array.from({ length: W }, (_, i) => proj.geo(i + 0.5, 0)[0]);
  for (let j = 0; j < H; j++) {
    const lat = proj.geo(0, j + 0.5)[1];
    for (let i = 0; i < W; i++) {
      const code = sample(f, xs[i], lat);
      if (!Number.isFinite(code) || (!f.nx && code < 2)) continue;
      let color = palette.get(code);
      if (color === undefined) {
        const rgb = ramp.lookup(value(f, code));
        if (rgb) {
          rc.fillStyle = rgb;
          color = Number.parseInt(rc.fillStyle.slice(1), 16);
          color = 0xff000000 | ((color & 255) << 16) | (color & 65280) | (color >> 16);
        } else color = 0;
        palette.set(code, color);
      }
      pixels[j * W + i] = color;
    }
  }
  rc.putImageData(image, 0, 0);
  c.globalAlpha = 0.94;
  c.drawImage(raster, 0, 0);
  c.globalAlpha = 1;
}
async function loadTile(key) {
  const buf = await (await get('/tile/' + key)).arrayBuffer();
  let bytes = new Uint8Array(buf);
  if (bytes[0] === 31 && bytes[1] === 139)
    bytes = new Uint8Array(
      await new Response(
        new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip')),
      ).arrayBuffer(),
    );
  return new VectorTile(new Pbf(bytes)).layers;
}
async function basemap(s, { ox, oy }) {
  const z = Math.max(2, Math.min(13, Math.floor(s.z) - 1)),
    size = 256 * 2 ** (s.z - z),
    jobs = [],
    places = [];
  const under = surface(),
    over = surface(),
    bg = under.getContext('2d'),
    fg = over.getContext('2d');
  bg.fillStyle = '#101820';
  bg.fillRect(0, 0, W, H);
  for (let x = Math.floor(ox / size); x * size < ox + W; x++)
    for (let y = Math.floor(oy / size); y * size < oy + H; y++) {
      const key = [z, x, y].join('/');
      jobs.push(
        tile(key, () => loadTile(key)).then((layers) => {
          const left = x * size - ox,
            top = y * size - oy;
          for (const c of [bg, fg]) {
            c.save();
            c.beginPath();
            c.rect(left, top, size + 0.5, size + 0.5);
            c.clip();
          }
          for (const k of ['water', 'boundary', 'transportation', 'place']) {
            const layer = layers[k];
            for (let i = 0; i < layer?.length; i++) {
              const f = layer.feature(i),
                p = f.properties,
                xy = (a) => [left + (a.x * size) / f.extent, top + (a.y * size) / f.extent];
              if (k === 'place') {
                if (f.type === 1 && ['city', 'town', 'village'].includes(p.class) && p.name) {
                  const [x, y] = xy(f.loadGeometry()[0][0]);
                  if (x >= left && x < left + size && y >= top && y < top + size)
                    places.push({
                      x,
                      y,
                      name: p.name,
                      rank: Number(p.rank) || 20,
                      big: p.class === 'city',
                    });
                }
                continue;
              }
              const road = k === 'transportation',
                major = road && ['motorway', 'trunk'].includes(p.class);
              if (
                (road &&
                  ((!major && !['primary', 'secondary', 'tertiary'].includes(p.class)) ||
                    f.type !== 2)) ||
                (k === 'boundary' && Number(p.admin_level) > 6)
              )
                continue;
              for (const pts of f.loadGeometry()) {
                const c = k === 'water' ? bg : fg;
                path(c, pts, xy);
                if (c === bg) {
                  c.fillStyle = '#16364c';
                  c.fill();
                  continue;
                }
                if (major) {
                  c.strokeStyle = '#000a';
                  c.lineWidth = 4;
                  c.stroke();
                }
                c.strokeStyle = major ? '#c6d4dde0' : road ? '#afc7d15c' : '#fff8';
                c.lineWidth = major ? 1.9 : road ? 1 : 1.5;
                if (!road) c.setLineDash([7, 5]);
                c.stroke();
                c.setLineDash([]);
              }
            }
          }
          bg.restore();
          fg.restore();
        }),
      );
    }
  const result = await Promise.allSettled(jobs);
  const used = [];
  for (const p of places.sort((a, b) => a.rank - b.rank || a.name.localeCompare(b.name))) {
    const { x, y, name } = p,
      size = p.big && p.rank < 9 ? 29 : 20,
      w = name.length * size * 0.55;
    if (
      x < w / 2 ||
      x > W - w / 2 ||
      y < 80 ||
      y > H - 90 ||
      used.some((a) => Math.abs(x - a.x) < (w + a.w) / 2 + 24 && Math.abs(y - a.y) < 54)
    )
      continue;
    used.push({ x, y, w });
    fg.font = '620 ' + size + 'px Inter, sans-serif';
    fg.lineJoin = 'round';
    fg.textAlign = 'center';
    fg.lineWidth = 5;
    fg.strokeStyle = '#06090efa';
    fg.strokeText(name, x, y);
    text(fg, name, x, y, size, 'white', 620, 'center');
  }
  return { under, over, partial: result.some((r) => r.status === 'rejected') };
}
// Retry failed tiles on the next render while retaining the successful tile cache.
const maps = memo(5, (map) => !map.partial);
let mount, layer;
export async function paintBase(s, f, other) {
  const base = surface(),
    c = base.getContext('2d');
  if (f.p === 'VOLUME') {
    if (!mount) {
      mount = surface();
      mount.style.cssText = 'width:1280px;height:720px;position:fixed;left:-4000px;top:0';
      document.body.append(mount);
      layer = surface();
    }
    const visible = visibleCells(f.data, s.floor, s.view === 'slice' ? s.slice : null);
    if (!visible.cells.length) throw Error('No echoes at this cutoff');
    render(
      mount,
      layer,
      {
        ...s,
        tilt: s.pitch,
        data: f.data,
        visible,
        selected: -1,
        scale: 1,
        zoom: 1,
        focus: null,
        marker: false,
        overlays: {},
        perspective: true,
      },
      false,
    );
    c.drawImage(mount, 0, 0, W, H);
    return { base, partial: false };
  }
  const proj = projection(s);
  const key = [s.lon, s.lat, s.z, Math.floor(Date.now() / 120000)].join();
  const map = await maps(key, () => basemap(s, proj));
  c.drawImage(map.under, 0, 0);
  weather(c, f, s, proj);
  if (other) {
    c.save();
    c.beginPath();
    c.rect(W * s.wipe, 0, W, H);
    c.clip();
    c.drawImage(map.under, 0, 0);
    weather(c, other, s, proj);
    c.restore();
  }
  c.drawImage(map.over, 0, 0);
  return { base, partial: map.partial };
}
export function outlines(c, s, alerts) {
  const { screen } = projection(s);
  for (const a of [...alerts].sort(
    (a, b) => Number(a.id === s.focusId) - Number(b.id === s.focusId),
  )) {
    for (const ring of a.paths) {
      path(c, ring, screen);
      c.closePath();
      c.strokeStyle = '#000b';
      c.lineWidth = 9;
      c.stroke();
      if (a.id === s.focusId) {
        c.strokeStyle = '#fff';
        c.lineWidth = 7;
        c.stroke();
      }
      c.lineWidth = 4;
      c.strokeStyle = a.color;
      c.stroke();
    }
  }
}
