import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { decode, visibleCells } from './data.mjs';
import { camera, raster } from './render.mjs';

// Independent reference. Intersect a pixel ray with the entire lattice and
// sample every positive-length interval, starting at the camera.
function expected(cam, values, threshold, px, py, w, h) {
  const { c, s, u, v, k, scale, row } = cam;
  const b = (h / 2 - 6 - py) / k,
    a = (px - w / 2) / k;
  const orig = [c * a + s * v * b, -s * a + c * v * b, 9 + (u * b) / scale];
  const dir = [-s * u, -c * u, v / scale];
  const times = [];
  for (let j = 0; j < 3; j++) {
    if (Math.abs(dir[j]) < 1e-12) continue;
    const lo = j === 2 ? 0 : -40,
      hi = j === 2 ? 18 : 40;
    times.push((lo - orig[j]) / dir[j], (hi - orig[j]) / dir[j]);
    for (let d = lo + 0.25; d < hi; d += 0.5) times.push((d - orig[j]) / dir[j]);
  }
  times.sort((x, y) => y - x);
  for (let j = 1; j < times.length; j++) {
    if (times[j - 1] - times[j] < 1e-9) continue;
    const t = (times[j - 1] + times[j]) / 2;
    const x = orig[0] + dir[0] * t,
      y = orig[1] + dir[1] * t,
      z = orig[2] + dir[2] * t;
    if (Math.abs(x) > 40 || Math.abs(y) > 40 || z < 0 || z > 18) continue;
    const iy = Math.round((y + 40) * 2);
    if (row != null && iy !== (row + 40) * 2) continue;
    const id = (Math.round(z * 2) * 161 + iy) * 161 + Math.round((x + 40) * 2);
    if (values[id] >= threshold) return id;
  }
  return -1;
}

test('reject empty and truncated data', () => {
  assert.throws(() => decode({}, new ArrayBuffer(0)));
  assert.throws(() =>
    decode(
      { n: 161, nz: 37, half: 40, top: 18, first: 1, last: 9, count: 1, version: 1 },
      new ArrayBuffer(31),
    ),
  );
});
for (const station of process.env.HOOKECHO_STATIONS?.split(',') ?? ['KTLX', 'KBMX', 'KTLH']) {
  test(station + ' visible ray and gate correspondence', { skip: !process.env.HOOKECHO_PREVIEW }, () => {
    const file = process.env.HOOKECHO_PREVIEW + '/' + station;
    const meta = JSON.parse(readFileSync(file + '.json'));
    const raw = readFileSync(file + '.bin');
    const data = decode(meta, raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.length));
    assert.equal(data.beam(data.peak).dbz, meta.peak);
    for (const id of data.sorted) {
      const source = data.beam(id),
        [x, y, z] = data.xy(id);
      assert.ok(
        Math.max(Math.abs(x - source.x), Math.abs(y - source.y), Math.abs(z - source.height)) <= 0.25001,
      );
    }
    const w = 497,
      h = 381;
    for (const [view, angle, tilt, scale, floor, zoom = 1] of [
      ['3d', -0.37, 0.51, 1, 35],
      ['3d', 1.79, 0.1, 2, 30],
      ['3d', -2.7, 1.4, 3, 40],
      ['3d', 0.01, 0.04, 1, 15, 4],
      ['3d', 2.86, 1.54, 3, 15, 2],
      ['top', 0, 0, 1, 35],
      ['slice', 0, 0, 2, 20],
    ]) {
      const slice = data.xy(data.peak)[1];
      const cam = camera({ view, angle, tilt, zoom, scale, slice }, w, h);
      const { cells } = visibleCells(data, floor, view === 'slice' ? slice : null);
      const ids = raster(data, cells, cam, w, h, 1, new Uint8ClampedArray(w * h * 4));
      let hits = 0,
        errors = 0,
        probes = 0;
      for (let y = 0; y < h; y += 7)
        for (let x = 0; x < w; x += 7) {
          const ref = expected(cam, data.values, floor, x + 0.5, y + 0.5, w, h);
          if (ref !== ids[y * w + x]) errors++;
          if (ref >= 0) hits++;
          probes++;
        }
      console.log(station, view, scale, probes, 'probes', hits, 'returns', errors, 'differences');
      assert.ok(hits > 0);
      assert.equal(errors, 0);
    }
  });
}
