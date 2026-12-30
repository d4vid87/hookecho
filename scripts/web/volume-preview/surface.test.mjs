import test from 'node:test';
import assert from 'node:assert/strict';
import { volume } from './surface.mjs';
import { camera, colors, paintSection, raster } from './render.mjs';
import { transect } from './data.mjs';

const n = 161,
  center = 18 * n * n + 80 * n + 80;
const size = 201,
  middle = 94 * size + 100;
function fixture(product = 'ref') {
  const values = new Float32Array(n * n * 37).fill(-Infinity);
  values[center] = product === 'vel' ? -42 : 55;
  values[center + 1] = product === 'vel' ? 42 : 50;
  const image = { width: size, height: size, data: new Uint8ClampedArray(size * size * 4) };
  const cam = camera({ view: '3d', angle: 0, tilt: 0.2, zoom: 6, scale: 1 }, size, size);
  cam.light = 0;
  const data = { values, product, meta: { n, nz: 37 } };
  const cache = {};
  const draw = (cells) => volume(data, cells, cam, image, 1, cache, colors(product), 35);
  return { draw, data, cam, cache, image };
}

test('lit echo edges taper continuously, pick only contributors and stop at finite range', () => {
  const { draw, image, data, cache, cam } = fixture();
  const ids = draw([center]);
  assert.equal(ids[middle], center);
  const opacity = Array.from({ length: 10 }, (_, i) => image.data[(middle + i) * 4 + 3]);
  assert.ok(new Set(opacity).size > 5);
  assert.ok(opacity.every((a, i) => !i || a <= opacity[i - 1]));
  assert.equal(ids[middle + 12], -1);
  assert.equal(data.values[center], 55);
  assert.equal(data.values[center - 1], -Infinity);
  // Switch to plan at exactly the same resolution, then back with a different filter.
  const top = camera({ view: 'top', zoom: 1, scale: 1 }, size, size);
  raster(data, [center], top, size, size, 1, image.data, cache);
  assert.equal(cache.ids[middle], center);
  assert.ok(draw([]).every((id) => id === -1));
  cam.light = 1;
  assert.ok(draw([center + 1]).every((id) => id === -1 || id === center + 1));
});

test('opposite radial velocities do not create a false calm band', () => {
  const { draw, image, data } = fixture('vel');
  const ids = draw([center, center + 1]);
  for (let i = middle; i <= middle + 5; i++) {
    assert.ok(ids[i] === center || ids[i] === center + 1);
    assert.deepEqual([...image.data.slice(i * 4, i * 4 + 3)], colors('vel')(data.values[ids[i]]));
  }
});

test('a smooth flat slice masks gaps and samples only the requested line', () => {
  const { data, image, cache } = fixture();
  const line = transect([0, -3], [0, 3]);
  const cam = camera({ view: 'slice', line, zoom: 2, scale: 1 }, size, size);
  cam.section = true;
  volume(data, [center], cam, image, 1, cache, colors('ref'), 35);
  paintSection(data, 35, cam, size, size, 1, image.data, cache.ids, true);
  assert.equal(cache.ids[middle], center);
  assert.equal(cache.ids[middle + 5], -1);
  assert.equal(image.data[(middle + 5) * 4 + 3], 0);
  assert.ok(cache.ids.every((id) => id === -1 || id === center));
});
