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
