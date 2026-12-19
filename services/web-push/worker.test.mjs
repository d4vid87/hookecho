import assert from 'node:assert/strict';
import {DatabaseSync} from 'node:sqlite';
import {test} from 'node:test';
import worker, {PushStore, sendPush} from './worker.mjs';

const rawKey = async key => Buffer.from(await crypto.subtle.exportKey('raw', key)).toString('base64url');
const env = async () => {
  const keys = await crypto.subtle.generateKey({name: 'ECDSA', namedCurve: 'P-256'}, true, ['sign', 'verify']);
  const {d} = await crypto.subtle.exportKey('jwk', keys.privateKey);
  return {VAPID_SUBJECT: 'mailto:admin@example.test', VAPID_PUBLIC_KEY: await rawKey(keys.publicKey),
    VAPID_PRIVATE_KEY: d, NWS_USER_AGENT: 'HookEcho test (admin@example.test)'};
};
const browserSubscription = async () => {
  const keys = await crypto.subtle.generateKey({name: 'ECDH', namedCurve: 'P-256'}, true, ['deriveBits']);
  return {endpoint: 'https://fcm.googleapis.com/fcm/send/test', expirationTime: null,
    keys: {p256dh: await rawKey(keys.publicKey), auth: Buffer.alloc(16, 5).toString('base64url')}};
};
const context = database => ({storage: {sql: {exec(query, ...params) {
  if (/^\s*SELECT\b/i.test(query)) {
    const rows = database.prepare(query).all(...params);
    return {one: () => rows[0], toArray: () => rows};
  }
  if (params.length) database.prepare(query).run(...params);
  else database.exec(query);
}}}});

test('sender encrypts the payload and forbids redirects', async () => {
  const config = await env();
  const keys = {subject: config.VAPID_SUBJECT, publicKey: config.VAPID_PUBLIC_KEY, privateKey: config.VAPID_PRIVATE_KEY};
  const subscription = await browserSubscription();
  const payload = {expires: Date.now() + 120000, tag: 'a'.repeat(32), bulletin: 'official-message'};
  assert.equal(await sendPush({subscription, payload}, keys, async (url, init) => {
    assert.equal(url, subscription.endpoint);
    assert.equal(new Request(url, init).method, 'POST');
    assert.equal(init.redirect, 'error');
    assert.equal(init.headers.get('ttl'), '90');
    assert.equal(init.headers.get('content-encoding'), 'aes128gcm');
    assert.equal(init.headers.get('topic'), payload.tag);
    assert.match(init.headers.get('authorization'), /^vapid /i);
    assert.doesNotMatch(Buffer.from(init.body).toString(), /official-message/);
    return new Response(null, {status: 201});
  }), 201);
  assert.equal(await sendPush({subscription, payload: {...payload, expires: 1}}, keys, () => assert.fail('expired')),
    0);
});

test('registry keeps opt-ins private, sends once, serves current bulletin state, and removes revoked endpoints', async () => {
  const database = new DatabaseSync(':memory:');
  const config = await env();
  const store = new PushStore(context(database), config);
  const endpoint = (path, method = 'GET', body) => store.fetch(new Request('https://app.test' + path,
    {method, ...(body ? {body: JSON.stringify(body)} : {})}));
  const subscribe = data => endpoint('/web-push/subscription', 'PUT', data);
  const subscription = await browserSubscription();
  const owner = '01'.repeat(32);
  const location = {id: 'a', lat: 35, lon: -97, revision: '11'.repeat(16), nickname: 'secret home'};
  assert.deepEqual(await (await endpoint('/web-push/config')).json(), {publicKey: config.VAPID_PUBLIC_KEY});
  assert.equal((await subscribe({owner, subscription, places: [location]})).status, 204);
  assert.equal((await subscribe({owner: '02'.repeat(32), subscription, places: [location]})).status, 409);
  const stored = database.prepare('SELECT owner, places FROM devices').get();
  assert.notEqual(stored.owner, owner);
  assert.doesNotMatch(stored.places, /secret home/);
  assert.equal((await worker.fetch(new Request('https://app.test/poll', {method: 'POST'}), {})).status, 404);

  const clock = offset => new Date(Date.now() + offset).toISOString();
  const start = {type: 'Feature', properties: {id: 'first', event: 'Tornado Warning', status: 'Actual',
    messageType: 'Alert', sent: clock(-30000), effective: clock(-30000), expires: clock(600000), instruction: 'Shelter.'},
    geometry: {type: 'Polygon', coordinates: [[[-98, 34], [-96, 34], [-96, 36], [-98, 36], [-98, 34]]]}};
  const update = {...start, properties: {...start.properties, id: 'update', messageType: 'Update',
    references: [{identifier: 'first', sent: start.properties.sent}], sent: clock(-10000), instruction: 'New instructions.'}};
  let features = [start], sent = 0, pushStatus = 201;
  const realFetch = globalThis.fetch;
  globalThis.fetch = async (url, init) => {
    if (url.startsWith('https://api.weather.gov/alerts/active?event=')) {
      assert.doesNotMatch(url, /point=|lat=|lon=/);
      return Response.json({features});
    }
    assert.equal(url, subscription.endpoint);
    assert.equal(init.redirect, 'error');
    sent++;
    return new Response(null, {status: pushStatus});
  };
  try {
    await endpoint('/poll', 'POST');
    await endpoint('/poll', 'POST');
    assert.equal(sent, 1);
    let current = await endpoint('/web-push/current?incident=first&bulletin=first');
    assert.deepEqual(await current.json(), {bulletin: 'first'});
    features = [start, update];
    pushStatus = 410;
    await endpoint('/poll', 'POST');
    await endpoint('/poll', 'POST');
    assert.equal(sent, 2);
    assert.equal(database.prepare('SELECT count(*) AS n FROM devices').get().n, 0);
    current = await endpoint('/web-push/current?incident=first&bulletin=first');
    assert.deepEqual(await current.json(), {bulletin: null});
    assert.equal((await endpoint('/web-push/subscription', 'DELETE', {owner})).status, 204);
  } finally {
    globalThis.fetch = realFetch;
    database.close();
  }
});

test('sibling bulletins acknowledge only their places and alarms drain bursts', async t => {
  const database = new DatabaseSync(':memory:');
  const config = await env();
  const ctx = context(database);
  let alarms = 0;
  ctx.storage.setAlarm = async () => { alarms++; };
  const store = new PushStore(ctx, config);
  const places = [{id: 'a', lat: 35, lon: -97, revision: '11'.repeat(16)},
    {id: 'b', lat: 35, lon: -93, revision: '22'.repeat(16)}];
  const insert = database.prepare('INSERT INTO devices VALUES (?, ?, ?, ?, ?, ?)');
  for (let i = 0; i < 41; i++) {
    insert.run(String(i), 'endpoint' + i, '{}', JSON.stringify(places), 'v1', Date.now() + 600000);
  }
  const clock = offset => new Date(Date.now() + offset).toISOString();
  const feature = (id, lon) => ({type: 'Feature', properties: {
    id, event: 'Tornado Warning', status: 'Actual', messageType: 'Update',
    references: [{identifier: 'parent', sent: clock(-60000)}],
    sent: clock(-30000), effective: clock(-30000), expires: clock(600000)},
    geometry: {type: 'Polygon', coordinates: [[[lon-1,34],[lon+1,34],[lon+1,36],[lon-1,36],[lon-1,34]]]}});
  const realFetch = globalThis.fetch;
  t.after(() => { globalThis.fetch = realFetch; database.close(); });
  globalThis.fetch = async () => Response.json({features: [feature('west', -97), feature('east', -93)]});
  const delivered = new Set();
  store.deliver = async (device, record, state, old, {payload}) => {
    assert.deepEqual(payload.places.map(p => p.id), [payload.bulletin === 'west' ? 'a' : 'b']);
    const key = device.owner + payload.tag;
    assert(!delivered.has(key));
    delivered.add(key);
    store.saveDelivery(device, record, JSON.stringify(state), 0, 0);
  };
  await store.poll(config);
  assert.equal(delivered.size, 40);
  await store.alarm();
  assert.equal(delivered.size, 80);
  await store.alarm();
  assert.equal(delivered.size, 82);
  assert.equal(alarms, 2);
  await store.poll(config);
  assert.equal(delivered.size, 82);
});
