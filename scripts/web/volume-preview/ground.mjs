// Invert the scan's radar-centered azimuthal equidistant projection. Tile
// coordinates use Web Mercator. Reproject the ground once per study window.
export function tilePosition(meta, x, y) {
  const east = x + meta.center[0],
    north = y + meta.center[1];
  const r = Math.hypot(east, north) / 6371,
    bearing = Math.atan2(east, north);
  const lat = (meta.lat * Math.PI) / 180,
    lon = (meta.lon * Math.PI) / 180;
  const phi = Math.asin(Math.sin(lat) * Math.cos(r) + Math.cos(lat) * Math.sin(r) * Math.cos(bearing));
  const lambda =
    lon +
    Math.atan2(Math.sin(bearing) * Math.sin(r) * Math.cos(lat), Math.cos(r) - Math.sin(lat) * Math.sin(phi));
  return [512 * (1 + lambda / Math.PI), 512 * (1 - Math.asinh(Math.tan(phi)) / Math.PI)];
}

// Offline studies and first run start with the radar's Midnight map. The
// live viewer receives the active colors from basemap_style.rs via sync_theme.
const midnight = {
  name: 'Midnight', slug: 'obsidian', land: '#000000', water: '#202020',
  label: '#e9e9e9', halo: '#000000', interstate: '#c3c3c3', motorway: '#929292',
  primary: '#656565', secondary: '#474747', stateLine: '#c1c1c1', county: '#818181',
};
const plain = { ...midnight, name: 'Plain', slug: 'plain', land: '#303431', water: null };
const aerial = { ...plain, name: 'USGS aerial', slug: 'aerial', label: '#ffffff' };
const color = (value) => typeof value === 'string' && /^#[0-9a-f]{6}(?:ff)?$/i.test(value);
export function groundStyle(style, choice = 'radar') {
  if (choice === 'aerial') return aerial;
  if (choice === 'plain') return plain;
  if (!style || typeof style.name !== 'string' || typeof style.slug !== 'string') return midnight;
  const imagery = style.slug === 'ridge' || style.slug === 'orbit';
  if (!imagery && (!color(style.land) || !color(style.water))) return midnight;
  for (const key of ['label', 'halo', 'interstate', 'motorway', 'primary', 'secondary', 'stateLine', 'county'])
    if (!color(style[key])) return midnight;
  return style;
}

// Match the radar's USGS underlay processing in tiles.rs before compositing
// echoes or geography. Transparent holes show the neutral ground below.
export function toneGround(bytes, slug) {
  if (slug === 'aerial') return;
  for (let i = 0; i < bytes.length; i += 4) {
    if (!bytes[i + 3]) continue;
    if (slug === 'ridge') {
      const shade = Math.max(-42, Math.min(60, bytes[i] - 180));
      bytes[i] = 51 + shade;
      bytes[i + 1] = 70 + shade;
      bytes[i + 2] = 49 + shade;
    } else {
      for (let j = i; j < i + 3; j++) bytes[j] = (bytes[j] * 3) >> 2;
    }
  }
}

let latest;
function imagery(meta, redraw, slug) {
  if (!meta.center || !Number.isFinite(meta.lat) || !Number.isFinite(meta.lon) || Math.abs(meta.lat) > 76)
    return;
  const key = [slug, meta.lat, meta.lon, ...meta.center].join();
  if (latest?.key === key) return latest;
  const map = (latest = { key, status: 'Loading' });
  const source = slug === 'ridge' ? 'USGSShadedReliefOnly' : 'USGSImageryOnly';
  const corners = [-40, 40].flatMap((x) => [-40, 40].map((y) => tilePosition(meta, x, y)));
  const bounds = (i) => [
    Math.floor(Math.min(...corners.map((c) => c[i]))),
    Math.floor(Math.max(...corners.map((c) => c[i]))),
  ];
  const [left, right] = bounds(0),
    [top, bottom] = bounds(1);
  const tiles = document.createElement('canvas');
  tiles.width = (right - left + 1) * 256;
  tiles.height = (bottom - top + 1) * 256;
  const context = tiles.getContext('2d');
  const jobs = [];
  for (let x = left; x <= right; x++)
    for (let y = top; y <= bottom; y++) {
      const img = new Image();
      img.crossOrigin = 'anonymous';
      img.src =
        'https://basemap.nationalmap.gov/arcgis/rest/services/' + source + '/MapServer/tile/10/' +
        y +
        '/' +
        ((x + 1024) % 1024);
      jobs.push(
        img.decode().then(() => {
          if (latest === map) context.drawImage(img, (x - left) * 256, (y - top) * 256, 256, 256);
        }),
      );
    }
  Promise.allSettled(jobs).then((results) => {
    if (latest !== map) return;
    const count = results.filter((r) => r.status === 'fulfilled').length;
    map.status = !count ? 'Unavailable' : count < jobs.length ? 'Partial' : '';
    if (!count) return redraw();
    const bytes = context.getImageData(0, 0, tiles.width, tiles.height).data;
    toneGround(bytes, slug);
    const pixels = new Uint32Array(bytes.buffer);
    const raster = new Uint32Array(1024 ** 2);
    // Interpolate the projection along 1.25 km segments.
    for (let row = 0; row < 1024; row++) {
      const y = ((row + 0.5) * 80) / 1024 - 40;
      let a = tilePosition(meta, -40, y);
      for (let col = 0; col < 1024; col += 16) {
        const b = tilePosition(meta, ((col + 16) * 80) / 1024 - 40, y);
        for (let i = 0; i < 16; i++) {
          const t = (i + 0.5) / 16;
          const u = Math.floor((a[0] + t * (b[0] - a[0]) - left) * 256),
            v = Math.floor((a[1] + t * (b[1] - a[1]) - top) * 256);
          raster[row * 1024 + col + i] = pixels[v * tiles.width + u] || (slug === 'ridge' ? 0xff314633 : 0xff313430);
        }
        a = b;
      }
    }
    map.raster = raster;
    redraw();
  });
  return map;
}

function texture(cache, style, map, water, tile) {
  if (cache.style !== style || cache.map !== map || cache.water !== water || cache.tile !== tile) {
    const t = document.createElement('canvas');
    t.width = t.height = 1024;
    const tc = t.getContext('2d');
    tc.fillStyle = style.land ?? (style.slug === 'ridge' ? '#334631' : '#303431');
    tc.fillRect(0, 0, 1024, 1024);
    if (map) tc.putImageData(new ImageData(new Uint8ClampedArray(map.buffer), 1024), 0, 0);
    if (water && style.water) {
      tc.save();
      tc.translate(512, 512);
      tc.scale(12.8, 12.8);
      tc.fillStyle = style.water;
      for (const polygon of water) tc.fill(polygon, 'evenodd');
      tc.restore();
    }
    if (tile) {
      tc.globalAlpha = 0.96;
      tc.drawImage(tile, -3.2, -3.2, 1030.4, 1030.4);
    }
    Object.assign(cache, { map, style, tile, water, canvas: t, texture: null });
  }
}

export function ground(ctx, cam, r, state, tile) {
  const { w, h, c, s, v, distance: D, k, ground: cache } = cam;
  const style = state.ground ?? midnight;
  const raster = ['ridge', 'orbit', 'aerial'].includes(style.slug);
  const world = raster && state.redraw ? imagery(state.data.meta, state.redraw, style.slug) : null;
  const water = state.geo?.map?.water;
  if (D || world?.raster || water?.length) texture(cache, style, world?.raster, water, tile);
  if (D) projectGround(ctx, cam, r);
  else {
    ctx.save();
    ctx.transform(k * c, -k * s * v, -k * s, -k * c * v, ...cam.project(0, 0));
    if (world?.raster || water?.length) ctx.drawImage(cache.canvas, -40, -40, 80, 80);
    else {
      ctx.fillStyle = style.land ?? (style.slug === 'ridge' ? '#334631' : '#303431');
      ctx.fillRect(-40, -40, 80, 80);
    }
    ctx.restore();
  }
  if (raster) {
    const source = style.slug === 'ridge' ? 'Shaded relief' : 'Aerial basemap';
    const status = world?.status ?? 'Unavailable';
    const label = 'USGS · ' + source + (status ? ' · ' + status : '');
    ctx.save();
    ctx.font = '11px Inter, sans-serif';
    ctx.textAlign = 'left';
    ctx.fillStyle = '#000c';
    const y = w < 520 ? h - 42 : h - 24;
    ctx.fillRect(6, y, ctx.measureText(label).width + 10, 19);
    ctx.fillStyle = '#ddd';
    ctx.fillText(label, 11, y + 14);
    ctx.restore();
  }
}

function projectGround(ctx, cam, r) {
  const { w, h, c, s, u, v, x, y, z, scale, distance: D, k, ground: cache } = cam;
  cache.texture ??= new Uint32Array(cache.canvas.getContext('2d').getImageData(0, 0, 1024, 1024).data.buffer);
  const W = Math.round(w * r),
    H = Math.round(h * r);
  if (cache.image?.width !== W || cache.image.height !== H) {
    cache.image = ctx.createImageData(W, H);
    cache.buf = new Uint32Array(cache.image.data.buffer);
  }
  const out = cache.buf.fill(0);
  const eyeZ = z * scale + v * D;
  for (let row = 0; row < H; row++) {
    const b = (h / 2 - 6 - (row + 0.5) / r) / (k * D),
      down = v - b * u;
    if (down <= 0) continue;
    const t = eyeZ / down,
      north = t * (u + b * v) - u * D;
    const d = (12.8 * t) / (r * k * D);
    let X = (x + s * north + 40) * 12.8 + c * d * (0.5 - (w * r) / 2),
      Y = (y + c * north + 40) * 12.8 - s * d * (0.5 - (w * r) / 2);
    for (let col = 0, p = row * W; col < W; col++, p++, X += c * d, Y -= s * d) {
      if (X >= 0 && X < 1024 && Y >= 0 && Y < 1024) out[p] = cache.texture[(Y | 0) * 1024 + (X | 0)];
    }
  }
  ctx.putImageData(cache.image, 0, 0);
}
