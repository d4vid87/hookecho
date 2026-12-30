// Level II sources come from the wxdata volume_preview exporter. Distances in km.
// Record offsets: node 0, dBZ 4, az 8, el 12, slant 16, height 20,
// time since first ray 24, gate 28, cut 30. Missing cells have no record.
// Rank and filter in product space, never through the display palette.
export const score = (product, value) =>
  product === 'vel' || product === 'srv' || product === 'rot'
    ? Math.abs(value)
    : product === 'cc'
      ? -value
      : value;
export function included(product, value, floor) {
  return Number.isFinite(value) && score(product, value) >= (product === 'cc' ? -floor : floor);
}
export function decode(meta, buffer) {
  const product = meta.product ?? 'ref';
  if (!['ref', 'vel', 'cc', 'sw', 'zdr', 'kdp'].includes(product)) throw Error('Invalid product');
  const { version, count, n, nz, half, top, first, last, cuts } = meta;
  if (
    version !== 1 ||
    n !== 161 ||
    nz !== 37 ||
    half !== 40 ||
    top !== 18 ||
    count * 32 !== buffer.byteLength ||
    count < 1 ||
    count > n * n * nz ||
    !(first < last)
  )
    throw Error('Invalid archive dimensions');
  const v = ArrayBuffer.isView(buffer)
    ? new DataView(buffer.buffer, buffer.byteOffset, buffer.byteLength)
    : new DataView(buffer);
  const records = new Int32Array(n * n * nz).fill(-1);
  const values = new Float32Array(records.length).fill(-Infinity);
  const sorted = new Uint32Array(count);
  const windows = new Map(cuts.map(([cut, a, b]) => [cut, [a, b]]));
  let peak = -1,
    prev = -1;
  for (let offset = 0; offset < buffer.byteLength; offset += 32) {
    const i = v.getUint32(offset, true),
      dbz = v.getFloat32(offset + 4, true);
    const time = first + v.getUint32(offset + 24, true);
    const window = windows.get(v.getUint8(offset + 30));
    if (
      i <= prev ||
      i >= records.length ||
      !Number.isFinite(dbz) ||
      !window ||
      time < window[0] ||
      time > window[1] ||
      time > last
    )
      throw Error('Invalid source record');
    prev = i;
    sorted[offset / 32] = i;
    records[i] = offset;
    values[i] = dbz;
    if (peak < 0 || score(product, dbz) > score(product, values[peak])) peak = i;
  }
  if (meta.peak !== values[peak]) throw Error('Incomplete archive');
  const xy = (i) => [
    ((i % n) - 80) * 0.5,
    ((Math.floor(i / n) % n) - 80) * 0.5,
    Math.floor(i / (n * n)) * 0.5,
  ];
  function beam(i) {
    const o = records[i];
    if (!(o >= 0)) return null;
    const f = (a) => v.getFloat32(o + a, true);
    const az = f(8),
      el = f(12),
      slant = f(16),
      height = f(20);
    const rad = Math.PI / 180,
      radius = (6371 * 4) / 3;
    const ground = radius * Math.atan2(slant * Math.cos(el * rad), radius + slant * Math.sin(el * rad));
    const x = ground * Math.sin(az * rad) - meta.center[0];
    const y = ground * Math.cos(az * rad) - meta.center[1];
    const [cx, cy] = xy(i);
    // WSR-88D nominal 0.95° half-power beam, fixed measured slant.
    const radiusAt = (a) => Math.hypot(radius + slant * Math.sin(a * rad), slant * Math.cos(a * rad));
    return {
      depth: radiusAt(el + 0.475) - radiusAt(el - 0.475),
      i,
      dbz: values[i],
      az,
      el,
      slant,
      height,
      x,
      y,
      offset: Math.hypot(x - cx, y - cy),
      time: first + v.getUint32(o + 24, true),
      gate: v.getUint16(o + 28, true),
      cut: v.getUint8(o + 30),
    };
  }
  return { meta, product, values, records, peak, xy, beam, sorted };
}

// Keep the full lattice coordinates (including source ray IDs). Only the
// selected square contributes to thresholding, extrema, profiles and picks.
export function restrictArea(data, span) {
  if (!(span >= 4 && span < 80)) return data;
  const { sorted, values, records, product, meta } = data;
  let count = 0,
    peak = -1;
  for (const id of sorted) {
    const x = id % meta.n,
      y = Math.floor(id / meta.n) % meta.n;
    if (Math.abs(x - 80) > span || Math.abs(y - 80) > span) {
      records[id] = -1;
      values[id] = -Infinity;
      continue;
    }
    sorted[count++] = id;
    if (peak < 0 || score(product, values[id]) > score(product, values[peak])) peak = id;
  }
  if (peak < 0) throw Error('No samples in selected area');
  return { ...data, meta: { ...meta, span, peak: values[peak] }, sorted: sorted.subarray(0, count), peak };
}

export function horizontal(data, floor, km) {
  const {
    values,
    product,
    meta: { n, nz },
  } = data;
  const k = Math.round(km * 2);
  const cells = [];
  let peak = -1;
  if (k >= 0 && k < nz)
    for (let i = k * n * n; i < (k + 1) * n * n; i++) {
      if (!included(product, values[i], floor)) continue;
      cells.push(i);
      if (peak < 0 || score(product, values[i]) > score(product, values[peak])) peak = i;
    }
  return { cells, peak };
}
// A published volume is immutable. Reuse the full-volume filter across camera
// and display changes, without retaining a previous scan or caching sections.
export function volumeFilter() {
  const filters = new WeakMap();
  return (data, floor) => {
    const last = filters.get(data);
    if (last && last.floor === floor) return last.result;
    const result = visibleCells(data, floor, null);
    filters.set(data, { floor, result });
    return result;
  };
}

export function visibleCells(data, floor, slice) {
  const {
    values,
    product,
    sorted,
    meta: { n },
  } = data;
  const cut = slice == null ? -1 : Math.round((slice + 40) * 2);
  // A section visits only its 161 × 37 nodes. Keep the same source order
  // (including tied maxima) as the full volume and skip all unmeasured nodes.
  if (cut >= 0) {
    const cells = [];
    let peak = -1;
    if (cut < n) {
      for (let start = cut * n; start < values.length; start += n * n) {
        for (let i = start; i < start + n; i++) {
          if (!included(product, values[i], floor)) continue;
          cells.push(i);
          if (peak < 0 || score(product, values[i]) > score(product, values[peak])) peak = i;
        }
      }
    }
    return { cells, peak };
  }
  const cells = new Uint32Array(sorted.length);
  let count = 0;
  for (let j = 0; j < sorted.length; j++) {
    const i = sorted[j];
    if (included(product, values[i], floor)) cells[count++] = i;
  }
  return { cells: cells.subarray(0, count), peak: count ? data.peak : -1 };
}

// Enumerate every positive-length interval in the segment's intersection
// with the 500 m lattice. Preserve original gate ids even for reversed lines.
export function transect(a, b) {
  if (![...a, ...b].every((v) => Number.isFinite(v) && Math.abs(v) <= 40)) return null;
  const dx = b[0] - a[0],
    dy = b[1] - a[1];
  const length = Math.hypot(dx, dy);
  if (length < 1) return null;
  const edges = [0, 1];
  for (let axis = 0; axis < 2; axis++) {
    if (a[axis] === b[axis]) continue;
    for (let edge = -39.75; edge < 40; edge += 0.5) {
      const t = (edge - a[axis]) / (b[axis] - a[axis]);
      if (t > 0 && t < 1) edges.push(t);
    }
  }
  edges.sort((l, r) => l - r);
  const index = (t) => Math.round((a[0] + dx * t) * 2 + 80) + 161 * Math.round((a[1] + dy * t) * 2 + 80);
  const columns = new Set();
  for (let i = 1; i < edges.length; i++) {
    if (edges[i] - edges[i - 1] > 1e-10) columns.add(index((edges[i] + edges[i - 1]) / 2));
  }
  return { a, b, dx, dy, length, index, columns };
}

// Rotate the actual sampling line around its midpoint. Clip the endpoints
// to the measured domain, always starting from the original cut.
export function swing(line, degrees) {
  const theta = (degrees * Math.PI) / 180;
  const c = Math.cos(theta),
    s = Math.sin(theta);
  const vector = [(line.dx * c - line.dy * s) / 2, (line.dx * s + line.dy * c) / 2];
  const center = line.a.map((v, i) => (v + line.b[i]) / 2);
  const end = (sign) => {
    let factor = 1;
    vector.forEach((d, i) => {
      if (Math.abs(d) > 1e-12)
        factor = Math.min(factor, (40 - Math.sign(sign * d) * center[i]) / Math.abs(d));
    });
    return center.map((v, i) => Math.min(40, Math.max(-40, v + sign * factor * vector[i])));
  };
  return transect(end(-1), end(1));
}

export function sectionCells(data, floor, line) {
  const cells = [];
  let peak = -1;
  for (const col of line.columns) {
    for (let id = col; id < data.values.length; id += data.meta.n ** 2) {
      const value = data.values[id];
      if (!included(data.product, value, floor)) continue;
      cells.push(id);
      if (peak < 0 || score(data.product, value) > score(data.product, data.values[peak])) peak = id;
    }
  }
  return { cells, peak };
}

// Bound retained decoded volumes, including the original beam-record buffers.
export function remember(history, data) {
  const prior = history.at(-1)?.meta;
  if (
    prior &&
    (prior.station !== data.meta.station ||
      prior.product !== data.meta.product ||
      prior.first >= data.meta.first ||
      prior.map?.[0] !== data.meta.map?.[0] ||
      prior.map?.[1] !== data.meta.map?.[1] ||
      data.meta.first - prior.last > 1800000)
  )
    history.length = 0;
  history.push(data);
  const bytes = (d) =>
    d.values.byteLength + d.records.byteLength + d.sorted.byteLength + (d.sourceBytes ?? d.meta.count * 32);
  while (
    history.length > 1 &&
    (history.length > 4 || history.reduce((sum, d) => sum + bytes(d), 0) > 64 * 1024 * 1024)
  )
    history.shift();
}

// Offset a transect along its left normal. Both endpoints must stay inside
// the measured square. Always translate from the original to avoid drift.
export function parallel(line) {
  const normal = [-line.dy / line.length, line.dx / line.length];
  let min = -Infinity,
    max = Infinity;
  for (const point of [line.a, line.b]) {
    normal.forEach((d, i) => {
      if (!d) return;
      const a = (-40 - point[i]) / d,
        b = (40 - point[i]) / d;
      min = Math.max(min, Math.min(a, b));
      max = Math.min(max, Math.max(a, b));
    });
  }
  const move = (p, distance) => p.map((v, i) => Math.max(-40, Math.min(40, v + distance * normal[i])));
  return {
    min: Math.ceil(min * 2) / 2,
    max: Math.floor(max * 2) / 2,
    at: (offset) => transect(move(line.a, offset), move(line.b, offset)),
  };
}

export const products = {
  ref: {
    name: 'Reflectivity',
    unit: 'dBZ',
    digits: 1,
    label: 'Minimum return',
    min: -32,
    max: 95,
    step: 0.5,
    ticks: [15, 20, 25, 30, 35, 40, 45, 50, 55, 60, 65, 70],
    domain: [-32, 96],
    description: 'Strongest reflectivity per cell. A bright return alone cannot identify debris.',
  },
  vel: {
    name: 'Radial velocity',
    unit: 'm/s',
    digits: 1,
    label: 'Minimum speed',
    min: 0,
    max: 100,
    step: 0.5,
    ticks: [-60, -45, -30, -15, 0, 15, 30, 45, 60],
    domain: [-100, 100],
    description:
      'Largest absolute radial velocity. Negative toward radar, positive away. Raw velocity may alias.',
  },
  cc: {
    name: 'Correlation',
    unit: 'CC',
    digits: 3,
    label: 'Maximum CC',
    min: 0,
    max: 1.1,
    step: 0.005,
    ticks: [0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1],
    domain: [0, 1.1],
    description:
      'Lowest correlation per cell. Low values also occur in weak signals and mixed precipitation.',
  },
};
products.zdr = {
  name: 'Differential reflectivity',
  unit: 'dB',
  digits: 2,
  label: 'Minimum ZDR',
  min: -8,
  max: 8,
  step: 0.1,
  ticks: [-4, -2, 0, 2, 4, 6, 8],
  domain: [-8, 8],
  description:
    'Largest horizontal versus vertical reflectivity difference per cell. Gates require ≥10 dBZ and CC ≥0.80.',
};
products.kdp = {
  name: 'Specific differential phase',
  unit: '°/km',
  digits: 2,
  label: 'Minimum KDP',
  min: -10,
  max: 15,
  step: 0.1,
  ticks: [-4, -2, 0, 2, 4, 6, 8, 10],
  domain: [-10, 15],
  description:
    'Highest estimated KDP per cell. Nine-gate fit with ≥7 samples, ≥10 dBZ and CC ≥0.80. Excludes phase scatter above 5° and estimates outside −10 to 15 °/km.',
};
products.sw = {
  name: 'Spectrum width',
  unit: 'm/s',
  digits: 1,
  label: 'Minimum width',
  min: 0,
  max: 63,
  step: 0.5,
  ticks: [0, 2, 4, 6, 8, 10, 12, 14],
  domain: [0, 63],
  description: 'Largest measured Doppler spectrum width per cell.',
};
products.srv = {
  ...products.vel,
  name: 'Storm-relative velocity',
  description:
    'Radial speed relative to the motion you set. Based on the raw velocity gate, which may alias.',
};
products.rot = {
  name: 'Rotation estimate',
  unit: 'm/s/km',
  digits: 1,
  label: 'Minimum shear',
  min: 0,
  max: 40,
  step: 0.5,
  ticks: [-15, -10, -5, 0, 5, 10, 15],
  domain: [-40, 40],
  description:
    'Local azimuthal shear estimate from raw velocity. Aliasing and noise can mimic rotation. Not a tornado detector.',
};
export function reading(value, product = 'ref') {
  const { digits, unit } = products[product];
  return value.toFixed(digits) + ' ' + unit;
}

// Both estimates use the same signed velocity winner as the source view.
// Azimuth is clockwise from true north. Motion is the direction of travel.
export function deriveWind(data, product, toward, knots) {
  if (data.product !== 'vel' || !['rot', 'srv'].includes(product)) throw Error('Velocity required');
  if (
    !Number.isFinite(toward) ||
    !Number.isFinite(knots) ||
    toward < 0 ||
    toward > 360 ||
    knots < 0 ||
    knots > 200
  )
    throw Error('Invalid motion');
  const { n } = data.meta,
    total = data.values.length,
    values = new Float32Array(total).fill(-Infinity);
  const sorted = new Uint32Array(data.sorted.length),
    rad = Math.PI / 180;
  let peak = -1,
    count = 0;
  // Use a plane fit in a 2 km neighborhood on one sweep. Reject one-sided
  // samples, large velocity discontinuities and poorly constrained fits.
  const length = product === 'rot' ? total : 0;
  const east = new Float32Array(length),
    north = new Float32Array(length),
    cut = new Uint8Array(length);
  if (product === 'rot')
    for (const id of data.sorted) {
      const b = data.beam(id);
      east[id] = b.x;
      north[id] = b.y;
      cut[id] = b.cut;
    }
  for (const id of data.sorted) {
    const b = data.beam(id);
    let value;
    if (product === 'srv') {
      value = b.dbz - knots * (1852 / 3600) * Math.cos((toward - b.az) * rad) * Math.cos(b.el * rad);
    } else {
      if (b.slant < 5) continue;
      const c = Math.cos(b.az * rad),
        s = Math.sin(b.az * rad);
      const ix = id % n,
        iy = Math.floor(id / n) % n;
      let xx = 0,
        xy = 0,
        yy = 0,
        xv = 0,
        yv = 0,
        left = 0,
        right = 0,
        num = 0,
        fold = false;
      let mx = 0,
        my = 0,
        mv = 0;
      for (let dy = -2; dy <= 2; dy++)
        for (let dx = -2; dx <= 2; dx++) {
          if (ix + dx < 0 || ix + dx >= n || iy + dy < 0 || iy + dy >= n) continue;
          const i = id + dx + dy * n;
          if (!Number.isFinite(data.values[i]) || cut[i] !== cut[id]) continue;
          const e = east[i] - east[id],
            a = north[i] - north[id];
          if (e * e + a * a > 1.25 * 1.25) continue;
          const x = c * e - s * a,
            y = s * e + c * a,
            d = data.values[i] - b.dbz;
          if (Math.abs(d) > 30) {
            fold = true;
            continue;
          }
          if (x < -0.25) left++;
          if (x > 0.25) right++;
          xx += x * x;
          xy += x * y;
          yy += y * y;
          xv += x * d;
          yv += y * d;
          mx += x;
          my += y;
          mv += d;
          num++;
        }
      if (fold || num < 7 || left < 2 || right < 2) continue;
      xx -= (mx * mx) / num;
      xy -= (mx * my) / num;
      yy -= (my * my) / num;
      xv -= (mx * mv) / num;
      yv -= (my * mv) / num;
      const determinant = xx * yy - xy * xy;
      if (determinant < 0.25) continue;
      value = (xv * yy - yv * xy) / determinant;
    }
    if (!Number.isFinite(value)) continue;
    values[id] = value;
    sorted[count++] = id;
    if (peak < 0 || Math.abs(values[id]) > Math.abs(values[peak])) peak = id;
  }
  if (peak < 0) throw Error('No usable Doppler samples');
  const sourceBytes = data.values.byteLength + data.sorted.byteLength + data.meta.count * 32;
  return {
    ...data,
    sourceBytes,
    motion: [toward, knots],
    meta: { ...data.meta, product, peak: values[peak], count },
    sorted: sorted.subarray(0, count),
    values,
    product,
    peak,
    beam(id) {
      const b = data.beam(id);
      return Number.isFinite(values[id]) ? { ...b, raw: b.dbz, dbz: values[id] } : null;
    },
  };
}
