import test from 'node:test';
import assert from 'node:assert/strict';
import { transect, sectionCells, remember, swing, restrictArea } from './data.mjs';
import { camera, paintSection, raster } from './render.mjs';

test('diagonal sections preserve the measured cells in either direction', () => {
  const a = [-40, -40],
    b = [40, 40];
  const line = transect(a, b);
  assert.equal(line.columns.size, 161);
  assert.deepEqual([...line.columns], [...transect(b, a).columns].reverse());
  assert.equal(transect(a, [-39.5, -40]), null);
  assert.equal(transect([41, 0], b), null);
  const values = new Float32Array(37 * 161 ** 2).fill(-Infinity);
  const id = 18 * 161 ** 2 + 80 * 161 + 80;
  values[id] = 54;
  values[id + 1] = 68;
  const data = { values, meta: { n: 161 } };
  assert.equal(sectionCells(data, 50, line).peak, id);
  const cam = camera({ view: 'slice', line, scale: 1, zoom: 1 }, 301, 301);
  const pixels = new Uint8ClampedArray(301 * 301 * 4);
  const ids = new Int32Array(301 * 301);
  paintSection(data, 50, cam, 301, 301, 1, pixels, ids);
  assert.equal(ids[144 * 301 + 150], id);
  assert.ok(ids.every((i) => i === id || i === -1));
  paintSection(data, 55, cam, 301, 301, 1, pixels, ids);
  assert.ok(ids.every((i) => i === -1));
});

test('history is bounded and never loops across a site change, time gap or restart', () => {
  const history = [];
  const add = (first, station = 'KTLX', bytes = 100) =>
    remember(history, {
      meta: { first, last: first + 30, station, count: 1 },
      values: { byteLength: bytes },
      records: { byteLength: 4 },
      sorted: { byteLength: 4 },
    });
  for (let n = 0; n < 6; n++) add(1000 * n);
  assert.equal(history.length, 4);
  add(2000000);
  assert.equal(history.length, 1);
  add(3000000, 'KBMX');
  assert.equal(history.length, 1);
  add(0, 'KBMX');
  assert.equal(history.length, 1);
  add(1000, 'KBMX', 35 * 1024 ** 2);
  add(2000, 'KBMX', 35 * 1024 ** 2);
  assert.equal(history.length, 1);
});

test('orbit and zoom keep focused echoes centered and pick the actual measured cell', () => {
  const n = 161;
  const focus = [-33, 16, 1.5];
  const id = (focus[0] + 40) * 2 + (focus[1] + 40) * 2 * n + focus[2] * 2 * n * n;
  const values = new Float32Array(n * n * 37);
  values[id] = 35.5;
  for (const angle of [-0.37, 0, 2, 4]) {
    const cam = camera({ view: '3d', focus, zoom: 4, scale: 2, tilt: 0.55, angle }, 401, 301);
    const [x, y] = cam.project(...focus);
    assert.ok(Math.abs(x - 200.5) < 1e-8 && Math.abs(y - 144.5) < 1e-8);
    const pixels = new Uint8ClampedArray(401 * 301 * 4);
    const scratch = {};
    raster({ meta: { n }, values }, [id], cam, 401, 301, 1, pixels, scratch);
    assert.equal(scratch.ids[144 * 401 + 200], id);
  }
});

test('offset sections preserve length and signed product extrema, excluding missing cells', async () => {
  const { parallel, visibleCells } = await import('./data.mjs');
  const line = transect([-10, 0], [20, 0]);
  const sweep = parallel(line);
  assert.equal(sweep.min, -40);
  assert.equal(sweep.max, 40);
  const offset = sweep.at(1.5);
  assert.deepEqual(offset.a, [-10, 1.5]);
  assert.deepEqual(offset.b, [20, 1.5]);
  const values = new Float32Array(37 * 161 ** 2).fill(-Infinity);
  const i = 83 * 161 + 80;
  values[i] = -43;
  values[i + 1] = 27;
  const data = { values, meta: { n: 161 }, product: 'vel', sorted: [i, i + 1], peak: i };
  assert.equal(sectionCells(data, 12, offset).peak, i);
  assert.deepEqual([...visibleCells(data, 30, null).cells], [i]);
  assert.equal(visibleCells(data, 44, 1.5).peak, -1);
  values[i] = 0.68;
  values[i + 1] = 0.99;
  data.product = 'cc';
  assert.deepEqual(sectionCells(data, 0.8, offset).cells, [i]);
  assert.equal(visibleCells(data, 0.8, 1.5).peak, i);
  assert.equal(sectionCells(data, 0.5, offset).peak, -1);
  const diag = parallel(transect([-35, -35], [35, 35]));
  assert.equal(diag.max, 7);
  assert.equal(diag.min, -7);
  assert.ok(Math.abs(diag.at(7).length - Math.hypot(70, 70)) < 1e-10);
});

test('rotating a section preserves the pivot and clips at grid edges', () => {
  const base = transect([-7, 3], [13, 3]);
  const rotated = swing(base, 90);
  assert.ok(Math.abs(rotated.a[0] - 3) < 1e-8);
  assert.equal(rotated.a[1], -7);
  assert.equal(rotated.b[1], 13);
  const edge = swing(transect([-20, 38], [20, 38]), 90);
  assert.equal(edge.b[1], 40);
  assert.equal(edge.a[1], 18);
});

test('drawn area excludes stronger outside beams even on upper cuts', () => {
  const center = 80 * 161 + 80, edge = center + 10, outside = edge + 1 + 161 ** 2;
  const values = new Float32Array(outside + 1).fill(-Infinity);
  values[center] = 35;
  values[edge] = 47;
  values[outside] = 70;
  const data = { sorted: Uint32Array.of(center,edge,outside), records: new Int32Array(values.length),
    values, meta: { n: 161, peak: 70 }, product: 'ref', peak: outside };
  assert.equal(restrictArea(data, 80), data);
  const result = restrictArea(data, 10);
  assert.deepEqual(Array.from(result.sorted), [center, edge]);
  assert.equal(result.peak, edge);
  assert.equal(result.meta.peak, 47);
  assert.equal(result.values[outside], -Infinity);
  assert.equal(result.records[outside], -1);
});
