import test from 'node:test';
import assert from 'node:assert/strict';
import { transect, sectionCells, remember } from './data.mjs';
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
