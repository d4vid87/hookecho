import test from 'node:test';
import assert from 'node:assert/strict';
import { horizontal } from './data.mjs';
import { cells, projection, warningLines, getBulletin } from './geography.mjs';
import { groundStyle, tilePosition, toneGround } from './ground.mjs';
import { historyFiles, historyFor, trend } from './evolution.mjs';
import { colors } from './render.mjs';
test('ground follows radar ink, with safe defaults and viewer-only overrides', () => {
  const midnight = groundStyle(null);
  assert.equal(midnight.land, '#000000');
  assert.equal(midnight.slug, 'obsidian');
  const theme = { ...midnight, slug: 'frost', name: 'Porcelain', land: '#eaf0f6' };
  assert.equal(groundStyle(theme), theme);
  assert.equal(groundStyle(theme, 'plain').slug, 'plain');
  assert.equal(groundStyle(theme, 'aerial').slug, 'aerial');
  assert.equal(groundStyle(theme, 'radar').slug, 'frost');
  assert.equal(groundStyle({ ...theme, primary: '' }), midnight);
  assert.equal(groundStyle({ ...theme, water: null }), midnight);
  for (const slug of ['ridge', 'orbit'])
    assert.equal(groundStyle({ ...theme, slug, water: null, land: null }).slug, slug);
});

test('USGS imagery uses radar shading, leaving holes transparent and raw aerial unchanged', () => {
  const pixels = Uint8ClampedArray.of(180, 200, 240, 255, 30, 34, 60, 0);
  const orbit = pixels.slice();
  toneGround(orbit, 'orbit');
  assert.deepEqual([...orbit], [135, 150, 180, 255, 30, 34, 60, 0]);
  const ridge = pixels.slice();
  toneGround(ridge, 'ridge');
  assert.deepEqual([...ridge], [51, 70, 49, 255, 30, 34, 60, 0]);
  toneGround(pixels, 'aerial');
  assert.deepEqual([...pixels], [180, 200, 240, 255, 30, 34, 60, 0]);
});

test('scan overlays recover from a temporary gateway failure without retrying missing bulletins', async (t) => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => new Response('reports'));
  fetch.mock.mockImplementationOnce(async () => new Response(null, { status: 502 }));
  const url = '/proxy/mesonet.agron.iastate.edu/geojson/sbw.py?ts=2013-05-20T20:20:50Z';
  assert.equal(await (await getBulletin(url)).text(), 'reports');
  assert.deepEqual(fetch.mock.calls.map((c) => c.arguments[0]), [url, url]);
  fetch.mock.mockImplementation(async () => new Response(null, { status: 404 }));
  await assert.rejects(getBulletin(url), /Layer unavailable/);
  assert.equal(fetch.mock.callCount(), 3);
  fetch.mock.mockImplementation(async () => new Response(null, { status: 503 }));
  await assert.rejects(getBulletin(url), /Layer unavailable/);
  assert.equal(fetch.mock.callCount(), 5);
});
test('street and radar projections agree around a non-central study window', () => {
  const m = { lat: 32.573, lon: -97.303, center: [52, 38] };
  for (const [x, y] of [
    [0, 0],
    [-40, 40],
    [40, -40],
  ]) {
    const [u, v] = tilePosition(m, x, y),
      [a, b] = projection(m)([
        (u / 512 - 1) * 180,
        (Math.atan(Math.sinh(Math.PI * (1 - v / 512))) * 180) / Math.PI,
      ]);
    assert.ok(Math.hypot(x - a, y - b) < 1e-6);
  }
});
test('polygon validity excludes future, expired, cancelled and off-window warnings', () => {
  const ms = Date.parse('2019-10-21T02:13Z');
  const feature = {
    properties: {
      phenomena: 'TO',
      significance: 'W',
      polygon_begin: new Date(ms).toISOString(),
      polygon_end: new Date(ms + 60000).toISOString(),
    },
    geometry: {
      type: 'MultiPolygon',
      coordinates: [
        [
          [
            [0, 0],
            [0, 1],
            [1, 0],
            [0, 0],
          ],
        ],
        [
          [
            [50, 50],
            [60, 50],
            [50, 60],
            [50, 50],
          ],
        ],
      ],
    },
  };
  const count = (t) => warningLines([feature], t, (p) => p).length;
  assert.equal(count(ms), 1);
  assert.equal(count(ms - 1), 0);
  assert.equal(count(ms + 60000), 0);
  feature.properties.status = 'CAN';
  assert.equal(count(ms), 0);
});
test('match cell reports to exact radar minute and split histories on jumps and gaps', () => {
  const end = Date.parse('2019-10-21T02:13Z');
  const record = '201910210213,E3,FWS,53,70,TVS,10,70,100,1.5,68,61,13.0,42.4,273,25,32.954,-96.702';
  const r = cells(
    [record, record.replace('0213', '0214'), record.replace('FWS', 'TLX')].join('\n'),
    'KFWS',
    end,
    (p) => p,
  );
  assert.equal(r.length, 1);
  assert.equal(r[0].toward, 93);
  const older = (n, dbz) => ({ ...r[0], time: end - 60000 * n, dbz });
  const list = [older(30, 62), older(10, 57), older(5, 58), ...r];
  assert.equal(historyFor(list, 'E3', end).length, 3);
  assert.equal(historyFor(list, 'E3', end + 60000).length, 0);
  assert.equal(trend(list, 3), 'Stronger echoes');
  list[2].xy = [200, 300];
  assert.equal(historyFor(list, 'E3', end).length, 1);
  assert.equal(trend(list, 1), 'Need 3 scans');
});
test('altitude fixes one plane, retains signed values and preserves holes and peak order', () => {
  const values = Float32Array.from([85, 22, 30, 15, -1, 2, -Infinity, 3, 7, 9, 1, 1]);
  for (const product of ['zdr', 'kdp', 'vel', 'cc']) {
    const d = { values, meta: { n: 2, nz: 3 }, product };
    const plane = horizontal(d, product === 'cc' ? 4 : -2, 0.5);
    assert.deepEqual(plane.cells, [4, 5, 7]);
    assert.equal(plane.peak, product === 'cc' ? 4 : 7);
    assert.equal(horizontal(d, 1, 1.5).peak, -1);
    for (const alt of [false, true]) assert.ok(colors(product, alt)(1).every(Number.isFinite));
  }
});

test('trend catalog crosses UTC midnight and keeps the pinned volume on a partial outage', async () => {
  const anchor = 'KFWS20250101_000322_V06';
  const before = 'KFWS20241231_235802_V06';
  const rows = [{ time: Date.parse('2024-12-31T23:58Z') }, { time: Date.parse('2025-01-01T00:03Z') }];
  const urls = [];
  const result = await historyFiles(rows, 'KFWS', anchor, async (url) => {
    urls.push(url);
    if (url.endsWith('2025/01/01/KFWS/')) throw Error('offline');
    const files = [before, before + '_MDM', before.replace('KFWS', 'KTLX'), anchor, before];
    return { ok: true, text: async () => files.map((name) => '<Key>path/' + name + '</Key>').join('') };
  });
  assert.deepEqual(result, [anchor, before]);
  assert.equal(urls.length, 2);
  assert.ok(urls.some((url) => url.endsWith('2024/12/31/KFWS/')));
  for (const row of rows) row.sampled = true;
  await historyFiles(rows, 'KFWS', anchor, (url) => urls.push(url));
  assert.equal(urls.length, 2, 'previously sampled history needs no catalog requests');
});
