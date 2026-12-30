import test from 'node:test';
import assert from 'node:assert/strict';
import { unpack, freshness, initialMinimum, scanMotion } from './live.mjs';
import { volumePacket } from '../fixtures/volume.mjs';

test('lit volume starts on intense cores and adapts to sparse and weak scans', () => {
  const initial = (values) =>
    initialMinimum({ values, sorted: values.keys(), meta: { peak: Math.max(...values) } });
  assert.equal(initial(Array(1200).fill(60)), 50);
  assert.equal(initial([62, ...Array(1200).fill(27.5)]), 27);
  assert.equal(initial([12, 9, 1]), -5);
  assert.equal(initial([-13, -24]), -16);
  assert.equal(initial([-31]), -32);
});
const host = { station: 'KRTX', lon: -122.96, lat: 45.53 };
const meta = {
  station: host.station,
  map: [host.lon, host.lat],
  object: 'KRTX20261220_024904_V06',
  first: 1000,
  last: 4000,
  completeMs: 5000,
  cuts: [
    [1, 1000, 2000],
    [2, 3000, 4000],
  ],
};
function packet(fields = {}) {
  return volumePacket({ ...meta, ...fields });
}
test('worker packet, beam geometry and scan freshness', () => {
  const data = unpack(packet(), host, null, 5000);
  assert.equal(data.beam(0).time, 1000);
  assert.ok(Math.abs(data.beam(0).depth - 0.9948) < 0.0001);
  assert.equal(freshness(meta, meta.last + 899999, false), '14 min ago');
  assert.equal(freshness(meta, meta.last + 900000, false), 'Stale · 15 min ago');
  assert.match(freshness(meta, meta.last + 900000, true), /Refresh failed/);
  assert.equal(freshness(null, 0, true), 'Unavailable');
});
test('reject mismatched, truncated, duplicate, future, and regressing volumes', () => {
  for (const fields of [
    { station: 'KMAX' },
    { product: 'vel' },
    { object: 'KMAX' },
    { map: [0, 0] },
    { cuts: [[1, 1000, 2000]] },
    { completeMs: 3000 },
    { completeMs: 100000 },
  ]) {
    assert.throws(() => unpack(packet(fields), host, null, 5000));
  }
  assert.throws(() => unpack(packet().subarray(0, -1), host, null, 5000));
  assert.throws(() => unpack(packet(), { ...host, archive: 'KRTX20261001_000000_V06' }, null, 5000));
  assert.throws(() => unpack(packet(), host, meta, 5000));
  assert.throws(() => unpack(packet(), host, { first: 2000, completeMs: 6000 }, 5000));
});

test('only carry observed motion to matching scans', () => {
  const motion = { at: 1000, until: 4000, source: 'Warning', toward: 220, knots: 15 };
  assert.deepEqual(scanMotion(motion, 1000).values, [220, 15]);
  assert.equal(scanMotion(motion, 999), null);
  assert.equal(scanMotion(motion, 4000), null);
  assert.equal(scanMotion({ ...motion, knots: 0 }, 2000), null);
  assert.equal(scanMotion({ ...motion, toward: 360 }, 2000), null);
  assert.equal(scanMotion(null, 2000), null);
});
