import { accelerated } from './gpu.mjs';
const solid = () => 1,
  mist = () => 0.075;
import { reconstruct, perspective, march } from './field.mjs';
import { ground } from './ground.mjs';
import { volume } from './surface.mjs';
import { included, reading, products } from './data.mjs';

const stops = [
  '#aaaaea',
  '#585cce',
  '#175ccb',
  '#138ae5',
  '#00751d',
  '#00bf00',
  '#ffec00',
  '#f30000',
  '#d50000',
  '#ae0000',
  '#f600aa',
  '#ffeaff',
];
const scales = {
  ref: [
    stops,
    [
      '#303052',
      '#5554a8',
      '#458ee9',
      '#1bc2dc',
      '#94e5f5',
      '#fff4cf',
      '#ffcd72',
      '#ff8d3d',
      '#fc4c37',
      '#cc2047',
      '#ef81d4',
      '#ffffff',
    ],
  ],
  vel: [
    ['#edfff4', '#78efbd', '#22cf63', '#167446', '#465060', '#ab3535', '#ef5039', '#ffb664', '#fff6ca'],
    ['#e7faff', '#86cbff', '#348cf6', '#2458b9', '#485266', '#a44820', '#ff8822', '#ffd44e', '#fffada'],
  ],
  cc: [
    ['#f7e7ff', '#de98ff', '#a355ff', '#6947c8', '#4782df', '#4cbddd', '#43cb76', '#ffde56', '#e85240'],
    ['#fff4d0', '#ffd26b', '#f99b44', '#e65d45', '#cc3971', '#913cac', '#6452ac', '#47599b', '#233d63'],
  ],
};
scales.srv = scales.vel;
scales.rot = [['#95fbff', '#299aff', '#164795', '#383848', '#a22540', '#ff4746', '#ffd897'], scales.vel[1]];
scales.zdr = [['#5251ae', '#51a4ef', '#667180', '#73d974', '#ffe457', '#ff8225', '#f3458d'], scales.ref[1]];
scales.kdp = [
  ['#755ac6', '#519bea', '#49556e', '#65d882', '#ffdb45', '#f97a29', '#f13458', '#ffbdf6'],
  scales.ref[1],
];
scales.sw = [
  ['#383d70', '#3275ad', '#00baa0', '#8cda42', '#ffd645', '#f56116', '#cf124e', '#ffeaff'],
  scales.ref[1],
];
const tables = new Map();
export function colors(product = 'ref', alternate = false) {
  const key = product + alternate;
  if (tables.has(key)) return tables.get(key);
  const ticks = products[product].ticks;
  const low = ticks[0],
    high = ticks.at(-1);
  const colors = scales[product][Number(alternate)];
  const table = Array.from({ length: 1101 }, (_, i) =>
    color(low + ((high - low) * i) / 1100, colors, low, high),
  );
  const lookup = (value) =>
    table[Math.min(1100, Math.max(0, Math.round((1100 * (value - low)) / (high - low))))];
  tables.set(key, lookup);
  return lookup;
}
export function color(dbz, stopsForProduct = stops, low = 15, high = 70) {
  const stops = stopsForProduct,
    last = stops.length - 1;
  const pos = Math.max(0, Math.min(last, (last * (dbz - low)) / (high - low)));
  const j = Math.floor(pos);
  const a = parseInt(stops[j].slice(1), 16),
    b = parseInt(stops[Math.min(last, j + 1)].slice(1), 16);
  return [16, 8, 0].map((s) => Math.round(((a >> s) & 255) * (1 - pos + j) + ((b >> s) & 255) * (pos - j)));
}
export const rgb = (d, product, alternate) => 'rgb(' + colors(product, alternate)(d).join(',') + ')';
export function prepare(canvas, limit) {
  const w = canvas.clientWidth,
    h = canvas.clientHeight;
  // Bound the per-pixel depth, selection and color allocations on HiDPI screens.
  const r = Math.min(window.devicePixelRatio || 1, limit, Math.sqrt(2400000 / Math.max(1, w * h)));
  const width = Math.max(1, Math.round(w * r)),
    height = Math.max(1, Math.round(h * r));
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  }
  const ctx = canvas.getContext('2d');
  ctx.setTransform(r, 0, 0, r, 0, 0);
  ctx.clearRect(0, 0, w, h);
  return { w, h, r, ctx };
}

export function camera(state, w, h) {
  const { view, angle, tilt, zoom, scale, slice } = state;
  if (view === 'slice' && state.line) {
    const line = state.line,
      { a, dx, dy, length } = line;
    const k = zoom * Math.min((w - 68) / length, (h - 92) / (18 * scale));
    const project = (x, y, z = 0) => [
      w / 2 + k * (((x - a[0]) * dx + (y - a[1]) * dy) / length - length / 2),
      h / 2 - 6 - k * (z - 9) * scale,
    ];
    return { line, project, k, scale, row: 0, c: dx / length, s: -dy / length, u: 1, v: 0 };
  }
  const a = view === '3d' ? angle : 0,
    b = view === 'top' ? Math.PI / 2 : view === 'slice' ? 0 : tilt;
  const c = Math.cos(a),
    s = Math.sin(a),
    u = Math.cos(b),
    v = Math.sin(b);
  const span = state.perspective ? (state.focus ? 107 : 133) : 80 * (Math.abs(c) + Math.abs(s));
  const k =
    zoom *
    Math.min(
      (w - (view === 'slice' ? 62 : w > 620 ? 90 : 56)) / span,
      (h - 92) / (span * v + 18 * scale * u),
    );
  // Translate both the axes and ray raster around the same measured pivot.
  const [east, north, height] = state.focus ?? [0, 0, 9];
  const shiftX = -k * (east * c - north * s);
  const shiftY = k * ((east * s + north * c) * v + (height - 9) * scale * u);
  const project = (x, y, z = 0) => [
    w / 2 + shiftX + k * (x * c - y * s),
    h / 2 - 6 + shiftY - k * ((x * s + y * c) * v + (z - 9) * scale * u),
  ];
  return { w, h, c, s, u, v, k, project, shiftX, shiftY, scale, row: view === 'slice' ? slice : null };
}

function axes(ctx, cam, state, w, h) {
  const { project: p, row } = cam;
  ctx.font = '11px Inter, sans-serif';
  ctx.textAlign = 'center';
  function line(a, b, col = '#35536c88') {
    ctx.beginPath();
    ctx.moveTo(...a);
    ctx.lineTo(...b);
    ctx.strokeStyle = col;
    ctx.lineWidth = 1;
    ctx.stroke();
  }
  const label = (text, [x, y], dx = 0, dy = 0) => {
    if (x + dx < 10 || x + dx > w - 10) return;
    ctx.fillStyle = '#9ab6cf';
    ctx.fillText(text, x + dx, y + dy);
  };
  if (cam.line) {
    const { a, b, length } = cam.line;
    for (let z = 0; z <= 18; z += 3) {
      line(p(...a, z), p(...b, z));
      label(z, p(...a, z), -14, 4);
    }
    label('A', p(...a), 0, 16);
    label('B', p(...b), 0, 16);
    label(length.toFixed(1) + ' km', p((a[0] + b[0]) / 2, (a[1] + b[1]) / 2), 0, 16);
    label('Height above radar · km', p((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, 18), 0, -14);
    return;
  }
  if (row !== null) {
    for (let z = 0; z <= 18; z += 3) {
      line(p(-40, row, z), p(40, row, z));
      label(z, p(-40, row, z), -12, 4);
    }
    for (let x = -40; x <= 40; x += 10) line(p(x, row), p(x, row, 18));
    label('W', p(-40, row), 0, 16);
    label('E', p(40, row), 0, 16);
    label('Height above radar · km', p(0, row, 18), 0, -14);
    return;
  }
  if (cam.distance) {
    const bx = cam.s > 0 ? 40 : -40,
      by = cam.c > 0 ? 40 : -40;
    const endA = [-bx, by],
      endB = [bx, -by];
    const left = p(...endA)[0] < p(...endB)[0] ? endA : endB;
    ctx.font = '12px Inter, sans-serif';
    for (let level = 0; level <= 6; level++) {
      const z = level * 3.048;
      const joint = p(bx, by, z);
      line(p(...endA, z), joint, '#d2d5d681');
      line(p(...endB, z), joint, '#d2d5d681');
      const point = p(...left, z);
      const interval = Math.abs(joint[1] - p(bx, by, z + 3.048)[1]);
      if (!level || interval < 3 || level % Math.ceil(18 / interval)) continue;
      if (point[0] > 50) {
        if (point[1] >= 9 && point[1] <= h - 9) label(level * 10 + ' kft', point, -25, 4);
      } else {
        const t = Math.min(1, Math.max(0, (50 - point[0]) / (joint[0] - point[0])));
        const pos =
          joint[0] > 50
            ? [50, point[1] + t * (joint[1] - point[1])]
            : [50, p(...(left === endA ? endB : endA), z)[1]];
        if (pos[1] < 9 || pos[1] > h - 9) continue;
        ctx.fillStyle = '#191919';
        ctx.fillRect(20, pos[1] - 8, 59, 16);
        label(level * 10 + ' kft', pos, 0, 4);
      }
    }
    for (const [level, color, text] of [
      [state.freezing, '#ffdc36', '0°C'],
      [state.ice, '#ff5555', '−20°C'],
    ]) {
      if (!Number.isFinite(level)) continue;
      const z = level * 0.3048,
        joint = p(bx, by, z);
      for (const end of [endA, endB]) line(p(...end, z), joint, color);
      ctx.fillStyle = color;
      ctx.fillText(text, joint[0], joint[1] - 4);
    }
    for (const pt of [endA, [bx, by], endB]) line(p(...pt), p(...pt, 18.288), '#ccc9');
    // At focal depth the local scale is k pixels/km.
    const km = [10, 5, 2, 1].find((d) => d * cam.k < Math.min(w * 0.28, 165));
    if (km) {
      // Leave room for Isosurface and the zoom controls on short phones.
      const length = km * cam.k,
        center = w < 510 && h <= 300 ? w * 0.25 : w / 2,
        x = center - length / 2;
      ctx.fillStyle = '#171717cd';
      ctx.fillRect(x - 7, 5, length + 14, 28);
      line([x, 29], [x + length, 29], '#eee');
      for (const edge of [x, x + length]) line([edge, 25], [edge, 29], '#eee');
      ctx.fillStyle = '#eee';
      ctx.fillText(km + ' km', center, 21);
    }
    if (cam.v > 0.08 && w > 500) {
      ctx.font = '600 14px Inter, sans-serif';
      for (const [x, y, name] of [
        [0, 38, 'NORTH'],
        [0, -38, 'SOUTH'],
        [38, 0, 'EAST'],
        [-38, 0, 'WEST'],
      ]) {
        const [xx, yy] = p(x, y);
        const margin = ctx.measureText(name).width / 2 + 3;
        if (xx < margin || xx > w - margin || yy < 16 || yy > h - 4) continue;
        ctx.strokeStyle = '#000';
        ctx.lineWidth = 3;
        ctx.strokeText(name, xx, yy);
        ctx.fillStyle = '#fff';
        ctx.fillText(name, xx, yy);
      }
    }
    return;
  }
  for (let q = -40; q <= 40; q += 5) {
    const col = q % 10 ? '#253d544f' : '#42648266';
    line(p(q, -40), p(q, 40), col);
    line(p(-40, q), p(40, q), col);
  }
  if (state.view === '3d' && !state.orbit) {
    const corners = [
      [-40, -40],
      [-40, 40],
      [40, 40],
      [40, -40],
    ];
    const [x, y] = corners.sort((a, b) => p(...a)[0] - p(...b)[0])[0];
    const backX = cam.s > 0 ? 40 : -40;
    const backY = cam.c > 0 ? 40 : -40;
    for (let z = 3; z <= 18; z += 3) {
      const far = p(backX, backY, z);
      line(p(-backX, backY, z), far, '#a4b9cb30');
      line(p(backX, -backY, z), far, '#a4b9cb30');
    }
    line(p(x, y), p(x, y, 18), '#6893b6');
    for (let z = 0; z <= 18; z += 6) {
      const [xx, yy] = p(x, y, z);
      line([xx - 3, yy], [xx + 3, yy], '#83a6c3');
      label(z === 18 ? '18 km' : z, [xx, yy], xx > 45 ? -23 : 23, 4);
    }
  }
  if (state.orbit) return;
  const [nx, ny] = p(0, 40),
    [sx, sy] = p(0, -40);
  label('N', [nx, ny], 0, -7);
  label('S', [sx, sy], 0, 15);
  const km = [10, 5, 2, 1].find((d) => d * cam.k < w * 0.25);
  const length = cam.k * km;
  if (length < w * 0.25) {
    line([19, 24], [19 + length, 24], '#8babc5');
    for (const x of [19, 19 + length]) line([x, 20], [x, 24], '#8babc5');
    label(km + ' km', [19 + length / 2, 16]);
  }
}

// Shoot a parallel ray through each pixel center inside a cell's projected
// bounding box. Intersect three pairs of slabs and retain the front face.
// Coordinates are in km, independent of the displayed height exaggeration.
export function raster(data, cells, cam, w, h, ratio, buffer, scratch = {}) {
  const { c, s, u, v, k, scale } = cam;
  const width = Math.round(w * ratio),
    height = Math.round(h * ratio);
  const size = width * height;
  if (scratch.ids?.length !== size || scratch.depths?.length !== size) {
    scratch.ids = new Int32Array(size);
    scratch.depths = new Float64Array(size);
  }
  const ids = scratch.ids.fill(-1);
  const depths = scratch.depths.fill(-Infinity);
  const px = k * ratio,
    ox = (w / 2 + (cam.shiftX ?? 0)) * ratio,
    oy = (h / 2 - 6 + (cam.shiftY ?? 0)) * ratio;
  const ex = 0.25 * px * (Math.abs(c) + Math.abs(s)),
    ey = ex * v + 0.25 * scale * u * px;
  const dx = -s * u,
    dy = -c * u,
    dz = v / scale;
  const ix = Math.abs(dx) < 1e-12 ? 0 : 1 / dx,
    iy = Math.abs(dy) < 1e-12 ? 0 : 1 / dy,
    iz = Math.abs(dz) < 1e-12 ? 0 : 1 / dz;
  const { n, nz } = data.meta;
  const lookup = colors(data.product, cam.alternate);
  const contrast = cam.row !== null || v === 1 ? 0 : (cam.light ?? 1);
  const plane = n * n;
  // Reverse the source order so closer cells populate depth early. Equal
  // depths still favor the first ID in the original list.
  const columns = !ix && !iy && iz > 0 ? (scratch.columns ??= new Float64Array(plane)).fill(NaN) : null;
  const reach = 0.25 * ((Math.abs(s) + Math.abs(c)) * u + scale * v);
  for (let index = cells.length - 1; index >= 0; index--) {
    const id = cells[index];
    const i = id % n,
      j = Math.floor(id / n) % n,
      l = Math.floor(id / plane);
    // At the boundary, clip the outer half cell to the requested window.
    const x = (i - 80) * 0.5,
      y = (j - 80) * 0.5,
      z = (l - 18) * 0.5;
    const xmin = i === 0 ? 0 : -0.25,
      xmax = i === n - 1 ? 0 : 0.25;
    const ymin = j === 0 ? 0 : -0.25,
      ymax = j === n - 1 ? 0 : 0.25;
    const zmin = l === 0 ? 0 : -0.25,
      zmax = l === nz - 1 ? 0 : 0.25;
    const cx = ox + px * (x * c - y * s),
      cy = oy - px * ((x * s + y * c) * v + z * scale * u);
    // Plan view sees only the highest sample. Compare exact projected
    // centers since cos(π/2) can shift one edge across a pixel boundary.
    if (columns) {
      if (columns[id % plane] === cy) continue;
      columns[id % plane] = cy;
    }
    const front = -(x * s + y * c) * u + z * scale * v;
    const left = Math.max(0, Math.ceil(cx - ex - 0.5)),
      right = Math.min(width - 1, Math.floor(cx + ex - 0.5));
    const bottom = Math.min(height - 1, Math.floor(cy + ey - 0.5));
    const first = Math.max(0, Math.ceil(cy - ey - 0.5));
    if (left > right || first > bottom) continue;
    const col = lookup(data.values[id]);
    // A parallel ray cannot reach farther forward than the frontmost
    // corner of the cell. Test this bound before the full slab intersection.
    const maxDepth = front + reach + 1e-9;
    for (let py = first; py <= bottom; py++) {
      const b = (cy - py - 0.5) / px,
        rz = (b * u) / scale;
      if (!iz && (rz < zmin || rz >= zmax)) continue;
      const tz = iz ? (zmax - rz) * iz : Infinity,
        ntz = iz ? (zmin - rz) * iz : -Infinity;
      for (let xx = left; xx <= right; xx++) {
        const pos = py * width + xx;
        if (maxDepth < depths[pos]) continue;
        const a = (xx + 0.5 - cx) / px,
          rx = a * c + b * s * v,
          ry = -a * s + b * c * v;
        if ((!ix && (rx < xmin || rx >= xmax)) || (!iy && (ry < ymin || ry >= ymax))) continue;
        const tx = ix ? ((ix > 0 ? xmax : xmin) - rx) * ix : Infinity;
        const ty = iy ? ((iy > 0 ? ymax : ymin) - ry) * iy : Infinity;
        const t = Math.min(tx, ty, tz);
        if (
          t <= ntz ||
          (ix && t <= ((ix > 0 ? xmin : xmax) - rx) * ix) ||
          (iy && t <= ((iy > 0 ? ymin : ymax) - ry) * iy)
        )
          continue;
        if (front + t < depths[pos]) continue;
        ids[pos] = id;
        depths[pos] = front + t;
        const light = 1 - contrast * (t === tz ? 0 : t === tx ? 0.12 : 0.06);
        const q = pos * 4;
        buffer[q] = col[0] * light;
        buffer[q + 1] = col[1] * light;
        buffer[q + 2] = col[2] * light;
        buffer[q + 3] = 255;
      }
    }
  }
  return ids;
}

// Sample precisely on the drawn plane, never a slab maximum.
export function paintSection(data, floor, cam, w, h, r, pixels, ids, smooth = false) {
  const width = Math.round(w * r),
    height = Math.round(h * r);
  const lookup = colors(data.product, cam.alternate);
  for (let x = 0; x < width; x++) {
    const along = ((x + 0.5) / r - w / 2) / cam.k;
    const t = 0.5 + along / (cam.line?.length ?? 80);
    const col = cam.line
      ? cam.line.index(t)
      : Math.round(along * 2 + 80) + Math.round(cam.row * 2 + 80) * data.meta.n;
    for (let y = 0; y < height; y++) {
      const z = 9 + (h / 2 - 6 - (y + 0.5) / r) / (cam.k * cam.scale);
      const id = col + Math.round(z * 2) * data.meta.n ** 2;
      const value = data.values[id];
      const i = y * width + x;
      if (z < 0 || z > 18 || t < 0 || t > 1 || !included(data.product, value, floor)) {
        ids[i] = -1;
        pixels[i * 4 + 3] = 0;
        continue;
      }
      if (!smooth || ids[i] < 0 || ['vel', 'srv', 'rot'].includes(data.product))
        pixels.set(lookup(value), i * 4);
      ids[i] = id;
      pixels[i * 4 + 3] = 255;
    }
  }
}
// Keep this contextual layer separate from the gate ID and depth buffers.
// Project the lowest available sample at or below 2 km, never a surface estimate.
const bases = new WeakMap();
function footprint(ctx, cam, data) {
  const n = data.meta.n;
  let base = bases.get(data);
  if (!base || base.alternate !== cam.alternate) {
    const tile = document.createElement('canvas');
    tile.width = tile.height = n;
    const context = tile.getContext('2d'),
      image = context.createImageData(n, n);
    const lookup = colors(data.product, cam.alternate);
    for (let col = 0; col < n * n; col++) {
      for (let z = 0; z <= 4; z++) {
        const id = col + z * n * n;
        const value = data.values[id];
        if (!Number.isFinite(value)) continue;
        if (z === 4 && data.beam(id).height > 2) continue;
        image.data.set(lookup(value), 4 * col);
        image.data[4 * col + 3] = data.product === 'ref' ? Math.min(255, Math.max(20, (value - 8) * 9)) : 255;
        break;
      }
    }
    context.putImageData(image, 0, 0);
    base = { tile, alternate: cam.alternate };
    bases.set(data, base);
  }
  if (cam.distance) return base.tile;
  const { c, s, k, v, project } = cam;
  ctx.save();
  ctx.transform(k * c, -k * s * v, -k * s, -k * c * v, ...project(0, 0));
  ctx.beginPath();
  ctx.rect(-40, -40, 80, 80);
  ctx.clip();
  ctx.globalAlpha = 0.71;
  ctx.imageSmoothingEnabled = true;
  ctx.drawImage(base.tile, -40.25, -40.25, 80.5, 80.5);
  ctx.restore();
}
import { paintGeography } from './geography.mjs';
const layers = new WeakMap();
export function render(canvas, layer, state, fast) {
  if (!canvas.clientWidth || !canvas.clientHeight) return () => -1;
  const { data, visible, selected } = state;
  const { w, h, r, ctx } = prepare(canvas, fast ? 0.7 : 1.65);
  const lit = state.view === '3d' && !state.orbit;
  let cache = layers.get(layer);
  if (!cache) {
    cache = { ground: {}, coreScratch: {}, shellScratch: {} };
    layers.set(layer, cache);
  }
  const baseCamera = camera({ ...state, perspective: lit }, w, h);
  const cam = lit ? perspective(baseCamera, state, w, h) : baseCamera;
  cam.light = state.light;
  cam.alternate = state.alternate;
  if (state.view !== 'slice') {
    cam.ground = cache.ground;
    ground(ctx, cam, r, state, lit && state.footprint !== false ? footprint(ctx, cam, data) : null);
  }
  if (state.grid !== false || state.view === 'slice') axes(ctx, cam, state, w, h);
  if (lit) paintGeography(ctx, cam, state, w, h);
  if (state.orbit && state.footprint !== false) footprint(ctx, cam, data);
  if (state.orbit) {
    const { a, b } = state.line ?? { a: [-40, state.slice], b: [40, state.slice] };
    ctx.font = '11px Inter, sans-serif';
    ctx.textAlign = 'center';
    const step = [3, 6, 9, 18].find((z) => z * cam.k * cam.u * cam.scale >= 15) ?? 18;
    for (let z = step; z <= 18; z += step) {
      const [x, y] = cam.project(...a, z);
      ctx.beginPath();
      ctx.moveTo(x, y);
      ctx.lineTo(...cam.project(...b, z));
      ctx.strokeStyle = '#f8ea7044';
      ctx.stroke();
      ctx.fillStyle = '#f8ea70';
      ctx.fillText(z + ' km', x + (cam.project(...b)[0] > x ? -22 : 22), y + 3);
    }
    ctx.strokeStyle = '#f8ea70';
    ctx.fillStyle = '#f8ea7010';
    ctx.beginPath();
    for (const p of [a, b, [...b, 18], [...a, 18]]) ctx.lineTo(...cam.project(...p));
    ctx.closePath();
    ctx.fill();
    ctx.stroke();
    for (const [pos, label] of [
      [a, state.line ? 'A' : 'W'],
      [b, state.line ? 'B' : 'E'],
    ]) {
      const [x, y] = cam.project(...pos);
      ctx.fillStyle = '#f8ea70';
      ctx.fillText(label, x, y + 16);
    }
  }
  // Keep the annotation and terrain layers at display resolution.
  const gpu = lit && !cache.software && !['vel', 'srv', 'rot'].includes(data.product);
  const budget = gpu ? (fast ? 125000 : 1100000) : fast ? 18000 : 160000;
  const sample = lit ? Math.min(r, Math.sqrt(budget / (w * h))) : r;
  const width = Math.max(1, Math.round(w * sample)),
    height = Math.max(1, Math.round(h * sample));
  if (layer.width !== width) layer.width = width;
  if (layer.height !== height) layer.height = height;
  const { angle, tilt, zoom, scale, slice, view } = state;
  const key = [
    data,
    visible,
    w,
    h,
    r,
    angle,
    tilt,
    zoom,
    scale,
    slice,
    view,
    state.focus,
    state.line,
    state.shell,
    state.floor,
    state.light,
    state.alternate,
    state.opacity,
    state.orbit,
    state.iso,
    state.curve,
    state.azimuth,
    state.elevation,
    fast,
  ];
  if (!cache.key || key.some((value, i) => value !== cache.key[i])) {
    const lc = layer.getContext('2d');
    if (!gpu) {
      if (cache.image?.width !== layer.width || cache.image.height !== layer.height)
        cache.image = lc.createImageData(layer.width, layer.height);
      else cache.image.data.fill(0);
    }
    cache.gpu = false;
    if (view === 'top') {
      raster(data, visible.cells, cam, w, h, r, cache.image.data, cache);
    } else if (lit) {
      const lookup = colors(data.product, cam.alternate);
      const rebuild = cache.scan !== data || cache.floor !== state.floor;
      if (rebuild) cache.core = reconstruct(data, visible.cells, state.floor, cache.coreScratch);
      if (rebuild || cache.shell !== !!state.envelope) {
        if (!state.envelope && cache.shell) cache.shellScratch = {};
        cache.outer = state.envelope ? reconstruct(data, state.envelope, state.floor - 15, cache.shellScratch) : null;
        cache.scan = data;
        cache.floor = state.floor;
        cache.shell = !!state.envelope;
      }
      const picture =
        gpu && accelerated(cache, cam, width, height, lookup, state, fast, products[data.product].domain);
      if (picture) {
        lc.clearRect(0, 0, width, height);
        lc.drawImage(picture, 0, 0);
        cache.gpu = true;
      } else {
        if (gpu) {
          cache.software = true;
          cache.key = null;
          return render(canvas, layer, state, fast);
        }
        let outer;
        if (cache.outer) {
          march(
            cache.outer,
            cam,
            cache.image,
            sample,
            lookup,
            { ...state, fast, iso: false, curve: mist },
            cache,
          );
          outer = cache.ids.slice();
          for (let i = 3; i < cache.image.data.length; i += 4) cache.image.data[i] *= state.opacity ?? 0.3;
        }
        march(
          cache.core,
          cam,
          cache.image,
          sample,
          lookup,
          { ...state, fast, curve: state.curve ?? solid },
          cache,
        );
        if (outer) for (let i = 0; i < outer.length; i++) if (cache.ids[i] < 0) cache.ids[i] = outer[i];
      }
    } else {
      const lookup = colors(data.product, cam.alternate);
      cam.section = view === 'slice' || state.orbit;
      volume(data, visible.cells, cam, cache.image, sample, cache, lookup, state.floor);
      // In a flat section, enforce the actual measurement under the pointer.
      // Smoothed colors must not fill missing levels or extend beyond A–B.
      if (view === 'slice') paintSection(data, state.floor, cam, w, h, r, cache.image.data, cache.ids, true);
    }
    if (!cache.gpu) lc.putImageData(cache.image, 0, 0);
    cache.key = key;
  }
  ctx.imageSmoothingEnabled = true;
  ctx.drawImage(layer, 0, 0, width / sample, height / sample);
  if (view === 'top') paintGeography(ctx, cam, state, w, h);
  if (view === 'top' && state.start) {
    ctx.strokeStyle = '#39ff14';
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(...cam.project(...state.start));
    if (state.end) ctx.lineTo(...cam.project(...state.end));
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(...cam.project(...state.start), 5, 0, Math.PI * 2);
    ctx.stroke();
  }
  const ids = cache.ids;
  const pick = cache.gpu
    ? (x, y) => {
        if (x < 0 || x >= w || y < 0 || y >= h) return -1;
        const point = [Math.floor(x * sample), Math.floor(y * sample)];
        const result = {},
          image = { width, height, data: new Uint8ClampedArray(4) };
        const lookup = colors(data.product, cam.alternate);
        march(
          cache.core,
          cam,
          image,
          sample,
          lookup,
          { ...state, fast, point, curve: state.curve ?? solid },
          result,
        );
        if (result.ids[0] < 0 && cache.outer)
          march(
            cache.outer,
            cam,
            image,
            sample,
            lookup,
            { ...state, fast, point, iso: false, curve: mist },
            result,
          );
        return result.ids[0];
      }
    : (x, y) =>
        x < 0 || y < 0 || x * sample >= width || y * sample >= height
          ? -1
          : (ids[Math.floor(y * sample) * width + Math.floor(x * sample)] ?? -1);
  if (selected >= 0 && (!lit || state.marker !== false)) {
    const [x, y] = cam.project(...data.xy(selected));
    if (x < 0 || y < 0 || x > w || y > h) return pick;
    const front = pick(x, y);
    const depth = (id) => {
      const [east, north, z] = data.xy(id);
      return -(east * cam.s + north * cam.c) * cam.u + z * cam.scale * cam.v;
    };
    const behind = front >= 0 && front !== selected && depth(front) > depth(selected) + 1e-8;
    ctx.save();
    if (behind) ctx.setLineDash([3, 2]);
    ctx.beginPath();
    ctx.arc(x, y, 7, 0, Math.PI * 2);
    ctx.strokeStyle = '#061426';
    ctx.lineWidth = 4;
    ctx.stroke();
    ctx.lineWidth = 2;
    ctx.strokeStyle = '#fff';
    ctx.stroke();
    ctx.fillStyle = '#071526';
    ctx.beginPath();
    ctx.arc(x, y, 2, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
    const text = reading(data.values[selected], data.product) + (behind ? '  ·  Inside' : '');
    ctx.font = '600 12px Inter, sans-serif';
    ctx.textAlign = 'center';
    const half = ctx.measureText(text).width / 2 + 9;
    const tx = Math.max(half + 3, Math.min(w - half - 3, x)),
      ty = y > 44 ? y - 28 : y + 28;
    ctx.fillStyle = '#071421fa';
    ctx.beginPath();
    ctx.roundRect(tx - half, ty - 11, half * 2, 22, 5);
    ctx.fill();
    ctx.strokeStyle = '#dceefa';
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.fillStyle = '#fff';
    ctx.fillText(text, tx, ty + 4);
  }
  return pick;
}
