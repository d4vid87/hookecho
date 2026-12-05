import assert from 'node:assert/strict';
import {test} from 'node:test';
import {activeWarnings, bulletinId, matchingPlaces, planNotification, pushEndpoint, subscriptionRequest} from './warnings.mjs';

const now = Date.parse('2026-04-11T20:00:00Z');
const iso = min => new Date(now + min * 60000).toISOString();
const polygon = {type: 'Polygon', coordinates: [
  [[0, 0], [4, 0], [4, 4], [0, 4], [0, 0]], [[1, 1], [2, 1], [2, 2], [1, 2], [1, 1]],
]};
function nws(id, props = {}, geometry = polygon) {
  return {geometry, properties: {id, event: 'Tornado Warning', status: 'Actual', messageType: 'Alert',
    effective: iso(-5), sent: iso(-5), expires: iso(15), ends: iso(10), instruction: 'Take shelter.', ...props}};
}
const reference = id => ({identifier: id, sent: iso(-5)});
const place = (id, lat, lon) => ({id, lat, lon, revision: '0'.repeat(32)});

test('only current actual polygon warnings are matched, with holes and boundary handling', () => {
  const warnings = activeWarnings([
    nws('a'), nws('test', {status: 'Test'}), nws('passed', {ends: iso(-1)}),
    nws('future', {effective: iso(1)}), nws('zone', {}, null), nws('watch', {event: 'Tornado Watch'}),
  ], now);
  assert.deepEqual(warnings.map(w => w.id), ['a']);
  assert.deepEqual(matchingPlaces(warnings[0], [
    place('outside', 0, 5), place('inside', 3, 3), place('hole', 1.5, 1.5), place('edge', 0, 4),
  ]).map(p => p.id), ['inside', 'edge']);
  assert.equal(warnings[0].expires, now + 600000);
});

test('a move, replacement, or cancellation cannot leave older geometry active', () => {
  const update = nws('b', {messageType: 'Update', references: [reference('a')], sent: iso(-2)});
  const latest = nws('c', {messageType: 'Update', references: [reference('b')], sent: iso(-1)});
  assert.deepEqual(activeWarnings([latest, update, nws('a')], now).map(w => [w.id, w.incident]), [['c', 'a']]);
  assert.deepEqual(activeWarnings([nws('a'), {...update, geometry: null}], now), []);
  assert.deepEqual(activeWarnings([nws('a'), latest, update, nws('cancel', {
    messageType: 'Cancel', references: [reference('c')], sent: iso(0),
  })], now), []);
  assert.deepEqual(activeWarnings([nws('a'), {...update, properties: {...update.properties, parameters: {
    VTEC: ['/O.CAN.KOUN.TO.W.0001.000000T0000Z-260411T2010Z/'],
  }}}], now), []);
});

test('a continuation survives a sibling cancellation and disjoint continuations remain addressable', () => {
  const first = nws('start');
  const properties = {messageType: 'Update', references: [reference('start')], sent: iso(-1)};
  const continued = nws('west', properties);
  const eastern = nws('east', properties, {type: 'Polygon', coordinates: [
    [[10, 0], [14, 0], [14, 4], [10, 4], [10, 0]],
  ]});
  const cancelled = nws('cancel', {...properties, messageType: 'Cancel'}, null);
  assert.deepEqual(activeWarnings([first, continued, cancelled], now).map(w => [w.id, w.incident]), [['west', 'start']]);
  const parts = activeWarnings([first, continued, eastern, cancelled], now);
  assert.deepEqual(parts.map(w => [w.id, w.incident]), [['east', 'start'], ['west', 'start']]);
  const saved = [place('west', 3, 3), place('east', 3, 13)];
  assert.deepEqual(parts.map(w => matchingPlaces(w, saved).map(p => p.id)), [['east'], ['west']]);
});

test('repeats and reordered coverage are quiet, while entry, instructions, and official threat matter', () => {
  const first = activeWarnings([nws('a')], now)[0];
  const a = place('A', 3, 3), b = place('B', 3, 3);
  let plan = planNotification(first, [a], undefined);
  assert.equal(plan.change, 'Warning');
  assert.equal(planNotification(first, [a], plan.state).change, null);
  assert.equal(planNotification(first, [a, b], plan.state).change, 'Newly covered place');
  assert.equal(planNotification(first, [], plan.state).change, null);
  assert.equal(planNotification({...first, instruction: 'Move to shelter.'}, [a], plan.state).change, 'Updated instructions');
  assert.equal(planNotification({...first, threat: 2}, [a], plan.state).change, 'Increased damage threat');
  plan = planNotification(first, [a, b], plan.state);
  assert.equal(planNotification(first, [b, a], plan.state).change, null);
});

test('endpoint allowlist restricts scheme, origin, provider path and token shape', () => {
  for (const endpoint of [
    'https://fcm.googleapis.com/fcm/send/AbCd_1-3:a', 'https://fcm.googleapis.com/wp/test',
    'https://updates.push.services.mozilla.com/wpush/v2/Abc_1', 'https://web.push.apple.com/a-B_c',
    'https://wns2-db5p.notify.windows.com/w/?token=a%2Bb%2Fc%3D',
  ]) assert.equal(pushEndpoint(endpoint), endpoint);
  for (const endpoint of [
    'http://fcm.googleapis.com/fcm/send/Abc', 'https://127.0.0.1/a',
    'https://fcm.googleapis.com:444/fcm/send/a', 'https://fcm.googleapis.com.attacker.test/fcm/send/a',
    'https://fcm.googleapis.com@localhost/fcm/send/a', 'https://user@fcm.googleapis.com/fcm/send/a',
    'https://fcm.googleapis.com/oauth/token', 'https://fcm.googleapis.com/fcm/send/a?next=private',
    'https://updates.push.services.mozilla.com/wpush/%2Fetc', 'https://web.push.apple.com/x#hidden',
    'https://fcm.googleapis.com/path/../fcm/send/a',
  ]) assert.equal(pushEndpoint(endpoint), null, endpoint);
});

test('subscriptions retain only needed fields and reject malformed keys, places and coordinates', async () => {
  const owner = 'ab'.repeat(32);
  const keys = await crypto.subtle.generateKey({name: 'ECDH', namedCurve: 'P-256'}, true, ['deriveBits']);
  const p256dh = Buffer.from(await crypto.subtle.exportKey('raw', keys.publicKey)).toString('base64url');
  const subscription = {endpoint: 'https://fcm.googleapis.com/wp/abc', expirationTime: null,
    keys: {p256dh, auth: Buffer.alloc(16).toString('base64url')}};
  const one = {...place('deadbeef', 33, -97), nickname: 'Home'};
  const data = await subscriptionRequest({owner, subscription, places: [one]});
  assert.deepEqual(data.places, [place('deadbeef', 33, -97)]);
  for (const places of [[one, one], [{...one, lat: 91}], [{...one, lat: '33'}]]) {
    assert.equal(await subscriptionRequest({owner, subscription, places}), null);
  }
  assert.equal(await subscriptionRequest({owner, subscription: {...subscription, keys: {...subscription.keys,
    p256dh: Buffer.from([4, ...Buffer.alloc(64)]).toString('base64url')}}, places: [one]}), null);
  assert.equal(await subscriptionRequest({owner: 'bad', subscription, places: [one]}), null);
  assert.equal(bulletinId('https://api.weather.gov/alerts/urn%3Aoid%3A2.2.2'), 'urn:oid:2.2.2');
  assert.equal(bulletinId('https://attacker.test/alerts/abc'), null);
});
