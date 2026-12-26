// Orthographic projection of measured cells. The same depth buffer that
// chooses the visible faces supplies the gate IDs for click inspection.
// Pure typed arrays keep the preview usable on machines without WebGL.
const stops = [
  '#405581',
  '#537ecd',
  '#44beef',
  '#1dcaa1',
  '#1db56a',
  '#95da43',
  '#f7de38',
  '#ff952b',
  '#f85032',
  '#d32848',
  '#ed67cb',
  '#ffe6ff',
];
export function color(dbz) {
  const pos = Math.max(0, Math.min(11, (dbz - 15) / 5));
  const j = Math.floor(pos);
  const a = parseInt(stops[j].slice(1), 16),
    b = parseInt(stops[Math.min(11, j + 1)].slice(1), 16);
  return [16, 8, 0].map((s) => Math.round(((a >> s) & 255) * (1 - pos + j) + ((b >> s) & 255) * (pos - j)));
}
export const rgb = (d) => 'rgb(' + color(d).join(',') + ')';
const palette = Array.from({ length: 256 }, (_, i) => color(i / 2 - 32));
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
  const span = 80 * (Math.abs(c) + Math.abs(s));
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
  return { c, s, u, v, k, project, shiftX, shiftY, scale, row: view === 'slice' ? slice : null };
}

function axes(ctx, cam, state, w) {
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
  ctx.beginPath();
  for (const [x, y] of [
    [-40, -40],
    [40, -40],
    [40, 40],
    [-40, 40],
  ])
    ctx.lineTo(...p(x, y));
  ctx.closePath();
  ctx.fillStyle = '#102337a6';
  ctx.fill();
  for (let q = -40; q <= 40; q += 5) {
    const col = q % 10 ? '#253d544f' : '#42648266';
    line(p(q, -40), p(q, 40), col);
    line(p(-40, q), p(40, q), col);
  }
  if (state.view === '3d') {
    const corners = [
      [-40, -40],
      [-40, 40],
      [40, 40],
      [40, -40],
    ];
    const [x, y] = corners.sort((a, b) => p(...a)[0] - p(...b)[0])[0];
    line(p(x, y), p(x, y, 18), '#6893b6');
    for (let z = 0; z <= 18; z += 6) {
      const [xx, yy] = p(x, y, z);
      line([xx - 3, yy], [xx + 3, yy], '#83a6c3');
      label(z === 18 ? '18 km' : z, [xx, yy], xx > 38 ? -18 : 19, 4);
    }
  }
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
  if (scratch.ids?.length !== size) {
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
    const col = palette[Math.max(0, Math.min(255, Math.round(data.values[id] * 2) + 64))];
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
        const light = cam.row !== null ? 1 : t === tz ? 1 : t === tx ? 0.73 : 0.88;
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

// Selecting a different gate only moves the inspection marker. Keep one
// backing image and picking surface per layer until the camera or data change.
// The pixel cap in prepare bounds the RGBA + ID + depth buffers to ~37 MiB.
// Sample precisely on the drawn plane, never a slab maximum.
export function paintSection(data, floor, cam, w, h, r, pixels, ids) {
  const width = Math.round(w * r),
    height = Math.round(h * r);
  ids.fill(-1);
  for (let x = 0; x < width; x++) {
    const t = 0.5 + ((x + 0.5) / r - w / 2) / (cam.k * cam.line.length);
    if (t < 0 || t > 1) continue;
    const col = cam.line.index(t);
    for (let y = 0; y < height; y++) {
      const z = 9 + (h / 2 - 6 - (y + 0.5) / r) / (cam.k * cam.scale);
      if (z < 0 || z > 18) continue;
      const id = col + Math.round(z * 2) * data.meta.n ** 2;
      const value = data.values[id];
      if (!Number.isFinite(value) || value < floor) continue;
      const i = y * width + x;
      ids[i] = id;
      const rgb = palette[Math.min(255, Math.max(0, Math.round(2 * value) + 64))];
      pixels.set(rgb, i * 4);
      pixels[i * 4 + 3] = 255;
    }
  }
}
const layers = new WeakMap();
export function render(canvas, layer, state, fast) {
  const { data, visible, selected } = state;
  const { w, h, r, ctx } = prepare(canvas, fast ? 0.7 : 1.65);
  const cam = camera(state, w, h);
  axes(ctx, cam, state, w);
  if (layer.width !== canvas.width) layer.width = canvas.width;
  if (layer.height !== canvas.height) layer.height = canvas.height;
  let cache = layers.get(layer);
  if (!cache) {
    cache = {};
    layers.set(layer, cache);
  }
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
  ];
  if (!cache.key || key.some((value, i) => value !== cache.key[i])) {
    const lc = layer.getContext('2d');
    if (cache.image?.width !== layer.width || cache.image.height !== layer.height)
      cache.image = lc.createImageData(layer.width, layer.height);
    else cache.image.data.fill(0);
    if (cam.line) {
      const size = layer.width * layer.height;
      if (cache.ids?.length !== size || cache.depths?.length !== size) {
        cache.ids = new Int32Array(size);
        cache.depths = new Float64Array(size);
      }
      paintSection(data, state.floor, cam, w, h, r, cache.image.data, cache.ids);
    } else {
      // Render a faint envelope first. Opaque cores always win, including
      // click inspection. Empty space never contributes color or a gate.
      if (state.shell && view === '3d' && state.envelope?.length) {
        raster(data, state.envelope, cam, w, h, r, cache.image.data, cache);
        const outer = cache.ids.slice();
        const pixels = cache.image.data;
        for (let i = 0; i < outer.length; i++) if (outer[i] >= 0) pixels[i * 4 + 3] = 76;
        raster(data, visible.cells, cam, w, h, r, pixels, cache);
        for (let i = 0; i < outer.length; i++) if (cache.ids[i] < 0) cache.ids[i] = outer[i];
      } else raster(data, visible.cells, cam, w, h, r, cache.image.data, cache);
    }
    lc.putImageData(cache.image, 0, 0);
    cache.key = key;
  }
  ctx.drawImage(layer, 0, 0, canvas.width / r, canvas.height / r);
  if (view === 'top' && state.start) {
    ctx.strokeStyle = '#86f6fb';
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
  const pick = (x, y) => ids[Math.floor(y * r) * layer.width + Math.floor(x * r)] ?? -1;
  if (selected >= 0) {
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
    const text = data.values[selected].toFixed(1) + ' dBZ' + (behind ? '  ·  Inside' : '');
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
