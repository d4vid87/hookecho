import test from 'node:test';
import assert from 'node:assert/strict';
import { unpack, freshness } from './live.mjs';
const host = { station: 'KRTX', lon: -122.96, lat: 45.53 };
const meta = {
  station: host.station,
  map: [host.lon, host.lat],
  center: [0, 0],
  object: 'KRTX20261220_024904_V06',
  first: 1000,
  last: 4000,
  completeMs: 5000,
  cuts: [
    [1, 1000, 2000],
    [2, 3000, 4000],
  ],
  version: 1,
  count: 1,
  n: 161,
  nz: 37,
  half: 40,
  top: 18,
  peak: 35,
};
function packet(fields = {}) {
  const head = new TextEncoder().encode(JSON.stringify({ ...meta, ...fields }));
  const bytes = new Uint8Array(4 + head.length + 32);
  const dv = new DataView(bytes.buffer);
  dv.setUint32(0, head.length, true);
  bytes.set(head, 4);
  dv.setFloat32(4 + head.length + 4, 35, true);
  dv.setFloat32(4 + head.length + 16, 60, true);
  dv.setUint8(bytes.length - 2, 1);
  return bytes;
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
    { object: 'KMAX' },
    { map: [0, 0] },
    { cuts: [[1, 1000, 2000]] },
    { completeMs: 3000 },
    { completeMs: 100000 },
  ]) {
    assert.throws(() => unpack(packet(fields), host, null, 5000));
  }
  assert.throws(() => unpack(packet().subarray(0, -1), host, null, 5000));
  assert.throws(() => unpack(packet(), host, meta, 5000));
  assert.throws(() => unpack(packet(), host, { first: 2000, completeMs: 6000 }, 5000));
});
