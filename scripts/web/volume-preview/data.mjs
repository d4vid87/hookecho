// Level II sources come from the wxdata volume_preview exporter. Distances in km.
// Record offsets: node 0, dBZ 4, az 8, el 12, slant 16, height 20,
// time since first ray 24, gate 28, cut 30. Missing cells have no record.
export function decode(meta, buffer) {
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
    if (peak < 0 || dbz > values[peak]) peak = i;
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
  return { meta, values, records, peak, xy, beam, sorted };
}

export function visibleCells(data, floor, slice) {
  const {
    values,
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
          if (values[i] === -Infinity || values[i] < floor) continue;
          cells.push(i);
          if (peak < 0 || values[i] > values[peak]) peak = i;
        }
      }
    }
    return { cells, peak };
  }
  const cells = new Uint32Array(sorted.length);
  let count = 0;
  for (let j = 0; j < sorted.length; j++) {
    const i = sorted[j];
    if (values[i] >= floor) cells[count++] = i;
  }
  return { cells: cells.subarray(0, count), peak: count ? data.peak : -1 };
}

// Enumerate every positive-length interval in the segment's intersection
// with the 500 m lattice. Preserve original gate ids even for reversed lines.
export function transect(a, b) {
  if (![...a, ...b].every(v => Number.isFinite(v) && Math.abs(v) <= 40)) return null;
  const dx = b[0] - a[0], dy = b[1] - a[1];
  const length = Math.hypot(dx, dy);
  if (length < 1) return null;
  const edges = [0, 1];
  for (let axis = 0; axis < 2; axis++) {
    if (a[axis] === b[axis]) continue;
    for (let edge = -39.75; edge < 40; edge += .5) {
      const t = (edge - a[axis]) / (b[axis] - a[axis]);
      if (t > 0 && t < 1) edges.push(t);
    }
  }
  edges.sort((l, r) => l - r);
  const index = t => Math.round((a[0] + dx*t)*2 + 80) + 161*Math.round((a[1] + dy*t)*2 + 80);
  const columns = new Set();
  for (let i=1; i<edges.length; i++) {
    if (edges[i] - edges[i-1] > 1e-10) columns.add(index((edges[i]+edges[i-1])/2));
  }
  return {a,b,dx,dy,length,index,columns};
}

export function sectionCells(data, floor, line) {
  const cells = [];
  let peak = -1;
  for (const col of line.columns) {
    for (let id = col; id < data.values.length; id += data.meta.n ** 2) {
      const value = data.values[id];
      if (!Number.isFinite(value) || value < floor) continue;
      cells.push(id);
      if (peak < 0 || value > data.values[peak]) peak = id;
    }
  }
  return {cells, peak};
}

// Bound retained decoded volumes, including the original beam-record buffers.
export function remember(history, data) {
  const prior = history.at(-1)?.meta;
  if (prior && (prior.station !== data.meta.station || prior.first >= data.meta.first ||
      prior.map?.[0] !== data.meta.map?.[0] || prior.map?.[1] !== data.meta.map?.[1] ||
      data.meta.first - prior.last > 1800000)) history.length = 0;
  history.push(data);
  const bytes = d => d.values.byteLength + d.records.byteLength + d.sorted.byteLength + d.meta.count*32;
  while (history.length > 1 && (history.length > 4 || history.reduce((sum,d)=>sum+bytes(d),0) > 64*1024*1024)) history.shift();
}
