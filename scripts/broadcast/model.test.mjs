import test from 'node:test';
import assert from 'node:assert/strict';
import { warnings, precip, motion, check, point, coords } from './model.mjs';

const t = Date.parse('2019-10-21T02:17:00Z'),
  site = { lon: -97, lat: 33 };
const feature = (sent, change = {}) => ({
  geometry: {
    type: 'MultiPolygon',
    coordinates: [
      [
        [
          [-97, 33],
          [-96.7, 33],
          [-97, 32.9],
          [-97, 33],
        ],
      ],
      [
        [
          [-97, 33],
          [-97, 32.9],
          [-97.1, 33],
          [-97, 33],
        ],
      ],
    ],
  },
  properties: {
    ps: 'Tornado Warning',
    wfo: 'FWD',
    year: 2019,
    phenomena: 'TO',
    eventid: 41,
    polygon_begin: new Date(sent).toISOString(),
    expire: new Date(t + 20e3).toISOString(),
    ...change,
  },
});
const select = (...features) => warnings({ features }, t, site, false);
test('replay uses the newest eligible event revision and all polygons, never later evidence', () => {
  const result = select(
    feature(t - 5),
    feature(t - 10, { tornadotag: 'OBSERVED' }),
    feature(t + 5, { status: 'CAN' }),
  );
  assert.equal(result.length, 1);
  assert.equal(result[0].paths.length, 2);
  assert.equal(result[0].evidence, '');
  assert.equal(select(feature(t - 10), feature(t, { status: 'CAN' })).length, 0);
  assert.equal(select(feature(t - 10, { expire: new Date(t).toISOString() })).length, 0);
  assert.throws(() => warnings({ features: [], pagination: { next: 'more' } }, t, site, true));
});
test('NWS updates replace the same VTEC event and preserve the source motion string', () => {
  const make = (id, sent) => ({
    ...feature(t),
    id,
    properties: {
      event: 'Tornado Warning',
      sent: new Date(sent),
      expires: new Date(t + 60000),
      parameters: {
        VTEC: ['/O.CON.KFWD.TO.W.0011.000000T0000Z/'],
        eventMotionDescription: ['NE at 20 mph'],
      },
    },
  });
  const events = warnings({ features: [make('2', t), make('1', t - 5000)] }, t, site, true);
  assert.equal(events.length, 1);
  assert.equal(events[0].sent, t);
  assert.equal(events[0].motion, 'NE at 20 mph');
});
test('reject stale comparison, expired warnings and lost camera, retain archive', () => {
  const s = { live: true, alerts: [], cams: [], time: t };
  assert.equal(check(s, t), '');
  assert.ok(check({ ...s, oldest: t - 20 * 60000 }, t));
  assert.ok(check({ ...s, checked: t, alerts: [{ expires: t }] }, t));
  assert.ok(check({ ...s, cams: [{ ready: () => false }] }, t));
  assert.equal(check({ ...s, live: false }, Date.now()), '');
});
test('coordinate and track consistency', () => {
  const xy = [-96.75, 32.93],
    loc = coords(...point(...xy, 10.5), 10.5);
  assert.ok(Math.hypot(loc[0] - xy[0], loc[1] - xy[1]) < 1e-9);
  const a = { xy, time: t };
  assert.equal(motion(a, a), null);
  const m = motion(a, { xy: [xy[0], xy[1] + 0.1], time: t + 600000 });
  assert.equal(m.heading, 0);
  assert.equal(Math.round(m.mph), 41);
});
test('precip flags preserve snow, convection, hail and unknowns', () => {
  assert.deepEqual([1, 3, 4, 6, 7, -1].map(precip), [
    'Rain',
    'Snow',
    undefined,
    'Convective',
    'Hail',
    undefined,
  ]);
});

test('cancellations without polygons and out-of-area revisions retire previous warning geometry', () => {
  const old = feature(t - 5000);
  const cancel = { ...feature(t, { status: 'CAN' }), geometry: null };
  assert.deepEqual(select(old, cancel), []);
  assert.deepEqual(select(cancel, old), []);
  assert.deepEqual(select(feature(t), cancel), []);
  const away = feature(t);
  away.geometry.coordinates = [
    [
      [
        [-120, 33],
        [-121, 34],
        [-121, 33],
        [-120, 33],
      ],
    ],
  ];
  assert.deepEqual(select(old, away), []);
  const live = (action, sent) => ({
    geometry: action === 'CAN' ? null : old.geometry,
    properties: {
      event: 'Tornado Warning',
      sent: new Date(sent),
      expires: new Date(t + 60000),
      parameters: { VTEC: ['/O.' + action + '.KFWD.TO.W.0011.000000T0000Z/'] },
    },
  });
  assert.deepEqual(warnings({ features: [live('NEW', t - 1000), live('CAN', t)] }, t, site, true), []);
});

test('a current SPC forecast has its own validity period while radar expires after 15 minutes', () => {
  const shot = { live: true, alerts: [], cams: [], time: t - 3600000 };
  assert.equal(check(shot, t), 'Check source time');
  assert.equal(check({ ...shot, expiry: t + 1 }, t), '');
  assert.equal(check({ ...shot, expiry: t }, t), 'Outlook expired');
  assert.ok(check({ ...shot, expiry: NaN }, t));
});
