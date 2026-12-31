import test from 'node:test';
import assert from 'node:assert/strict';
import { reconstruct, perspective, march } from './field.mjs';
import { camera, colors } from './render.mjs';
import { deriveWind, volumeFilter } from './data.mjs';
import { neighbors } from './live.mjs';
import { tilePosition } from './ground.mjs';

test('opaque, transparent and surface rays preserve real gate identity across a data gap', () => {
  const n = 161,
    nz = 37,
    values = new Float32Array(n * n * nz).fill(-Infinity);
  const center = 18 * n * n + 80 * n + 80;
  const near = center - 12 * n,
    far = center + 12 * n;
  values[near] = 50;
  values[far] = 65;
  const grid = reconstruct({ meta: { n, nz }, values, product: 'ref' }, [near, far], 40);
  assert.equal(grid.field[center], 0);
  assert.equal(grid.ids[center], -1);
  const state = { angle: 0, tilt: 0, zoom: 2, scale: 1, view: '3d', perspective: true };
  const size = 101;
  const cam = perspective(camera(state, size, size), state, size, size);
  const [x, y] = cam.project(0, -6, 9).map(Math.floor);
  const image = { width: size, height: size, data: new Uint8ClampedArray(size * size * 4) };
  for (const [curve, iso, want] of [
    [() => 1, false, near],
    [(v) => (v > 55 ? 1 : 0), false, far],
    [() => 0, false, -1],
    [() => 0, true, near],
  ]) {
    for (const point of [[x, y], null]) {
      const result = {};
      image.data.fill(0);
      march(grid, cam, image, 1, colors('ref'), { curve, iso, point }, result);
      assert.equal(result.ids[point ? 0 : x + y * size], want);
    }
  }
  assert.equal(values[center], -Infinity);
});

test('storm-relative projection and cross-beam velocity gradient use original tilt samples', () => {
  const n = 7,
    sorted = Array.from({ length: 49 }, (_, i) => i);
  const values = Float32Array.from(sorted, (i) => 10 + 2 * ((i % n) - 3) + 0.5 * (Math.floor(i / n) - 3));
  const data = {
    meta: { n },
    product: 'vel',
    sorted,
    values,
    beam(i) {
      return {
        az: 0,
        el: 0,
        slant: 40,
        x: (i % n) * 0.5,
        y: Math.floor(i / n) * 0.5,
        dbz: values[i],
        cut: 1,
      };
    },
  };
  const srv = deriveWind(data, 'srv', 0, 10);
  assert.ok(Math.abs(srv.values[24] - (10 - (10 * 1852) / 3600)) < 1e-5);
  assert.equal(srv.beam(24).raw, 10);
  assert.equal(deriveWind(data, 'srv', 90, 10).values[24], 10);
  assert.throws(() => deriveWind(data, 'srv', 360, 201));
  const rot = deriveWind(data, 'rot', 0, 0);
  assert.equal(rot.values[24], 4);
  assert.equal(rot.values[0], -Infinity);
  values[25] = -40;
  assert.equal(deriveWind(data, 'rot', 0, 0).values[24], -Infinity);
  assert.equal(values[24], 10);
});
test('nearby scans exclude metadata, other sites and distant times', () => {
  const a = 'KFWS20191021_021306_V06',
    b = 'KFWS20191021_021845_V06';
  const list = [a, b, b + '_MDM', b.replace('KFWS', 'KTLX'), b.replace('021845', '030000')]
    .map((x) => '<Key>prefix/' + x + '</Key>')
    .join('');
  assert.deepEqual(neighbors(list, a), [a, b]);
  assert.deepEqual(neighbors(list, 'KTLX20191021_021306_V06'), []);
});
test('radar origin and north/east offsets map to slippy tiles', () => {
  const meta = { center: [4, 5], lat: 0, lon: 0 };
  assert.deepEqual(tilePosition(meta, -4, -5), [512, 512]);
  assert.ok(tilePosition(meta, 0, -5)[0] > 512);
  assert.ok(tilePosition(meta, -4, 0)[1] < 512);
});

test('display updates reuse a filter while threshold or scan changes recompute real gate ids', () => {
  const scan = { meta: { n: 2 }, product: 'ref', sorted: [1, 0], values: [20, 40], peak: 1 };
  const filter = volumeFilter();
  const initial = filter(scan, 15);
  assert.deepEqual([...initial.cells], [1, 0]);
  assert.equal(filter(scan, 15), initial);
  assert.deepEqual([...filter(scan, 30).cells], [1]);
  assert.deepEqual([...filter({ ...scan, values: [25, 28] }, 30).cells], []);
});

function volume(n, nz) {
  const values = new Float32Array(n * n * nz).fill(50);
  values[0] = 25;
  return { meta: { n, nz }, product: 'ref', values };
}

const buffers = ['support', 'strength', 'best', 'ids', 'field'];

test('compatible reconstructions reuse scratch and clear stale contributions', () => {
  const data = volume(8, 4);
  const scratch = {};
  let grid = reconstruct(data, [0, 1], 20, scratch);
  const initial = { ...scratch };
  for (const [cells, floor] of [[[0, 1], 40], [[255], 40], [[255], 60], [[], 20]]) {
    const next = reconstruct(data, cells, floor, scratch);
    assert.notEqual(next, grid);
    for (const key of [...buffers, 'stencil']) assert.equal(scratch[key], initial[key]);
    assert.deepEqual(next, reconstruct(data, cells, floor));
    grid = next;
  }
});

test('grid size controls buffer reuse and row width controls stencil reuse', () => {
  const scratch = {};
  reconstruct(volume(4, 2), [0], 20, scratch);
  const initial = { ...scratch };
  reconstruct(volume(4, 4), [0], 20, scratch);
  for (const key of buffers) assert.notEqual(scratch[key], initial[key]);
  assert.equal(scratch.stencil, initial.stencil);
  const resized = { ...scratch };
  const data = volume(8, 1);
  const grid = reconstruct(data, [27], 20, scratch);
  for (const key of buffers) assert.equal(scratch[key], resized[key]);
  assert.notEqual(scratch.stencil, resized.stencil);
  assert.deepEqual(grid, reconstruct(data, [27], 20));
});

test('default results and separate core and shell scratch remain independent', () => {
  const data = volume(4, 3);
  for (const [core, shell] of [[undefined, undefined], [{}, {}]]) {
    const first = reconstruct(data, [1], 40, core);
    const outer = reconstruct(data, [0, 1], 25, shell);
    const expected = structuredClone(outer);
    for (const key of ['field', 'strength', 'ids']) assert.notEqual(first[key], outer[key]);
    reconstruct(data, [], 40, core);
    assert.deepEqual(outer, expected);
    if (!core) assert.deepEqual(first, reconstruct(data, [1], 40));
  }
});
