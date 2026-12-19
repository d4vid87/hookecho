import assert from 'node:assert/strict';
import {after, before, beforeEach, test} from 'node:test';
import {setImmediate as flush} from 'node:timers/promises';

// Exercise the public dialog and browser callbacks with no real push subscription.
let app;
const restore = [];
after(() => restore.forEach(reset => reset()));
before(async () => {
  const elements = new Map(), events = new Map(), requests = [], storage = new Map();
  const key = 'hookecho-web-push-v1';
  app = {
    requests, permission: 'granted', online: true, closed: [], writes: 0,
    saved: () => JSON.parse(storage.get(key) ?? 'null'),
    field: id => elements.get('place-push-' + id),
    async event(name) { events.get(name)(); await flush(); },
  };
  const registration = {
    active: true,
    async getNotifications() {
      return ['home', 'other'].map(id => ({
        data: {hookechoPush: true, places: [id]}, close: () => app.closed.push(id),
      }));
    },
    pushManager: {
      async getSubscription() { return app.subscription; },
      async subscribe() {
        if (app.revokeDuringSubscribe) app.permission = 'denied';
        return app.subscription = {
          toJSON: () => ({endpoint: 'https://push.example/sub'}),
          unsubscribe: async () => { app.subscription = null; },
        };
      },
    },
  };
  const mocks = {
    isSecureContext: true, PushManager: {}, Notification: {get permission() { return app.permission; }},
    navigator: {serviceWorker: {addEventListener() {}, getRegistration: async () => registration}},
    document: {getElementById(id) {
      const field = {showModal() { this.open = true; }, addEventListener(name, fn) { this[name] = fn; }};
      elements.set(id, field);
      return field;
    }},
    addEventListener: (name, callback) => events.set(name, callback),
    localStorage: {
      getItem: k => storage.get(k), setItem: (k, value) => storage.set(k, value),
      removeItem: k => storage.delete(k),
    },
    caches: {open: async () => ({async put(path, response) {
      app.writes++;
      if (app.outOfSpace) throw new Error('Quota exceeded');
      app.display = await response.json();
    }})},
    async fetch(path, options) {
      if (path === '/web-push/config') return Response.json({publicKey: 'AQID'});
      requests.push({path, method: options.method, body: JSON.parse(options.body)});
      if (!app.online) throw new Error('offline');
      return Response.json(app.failure ? {error: app.failure} : {}, {status: app.failure ? 503 : 200});
    },
  };
  for (const name of [...Object.keys(mocks), 'hookechoPlacePush', 'hookechoHasPlacePush', 'hookechoSyncPlacePush']) {
    const original = Object.getOwnPropertyDescriptor(globalThis, name);
    restore.push(() => {
      if (original) Object.defineProperty(globalThis, name, original);
      else delete globalThis[name];
    });
    if (name in mocks) Object.defineProperty(globalThis, name, {value: mocks[name], configurable: true});
  }
  app.reset = () => {
    storage.clear();
    events.get('storage')({key});
    requests.length = 0;
    Object.assign(app, {permission: 'granted', online: true, closed: [], writes: 0,
      failure: null, subscription: null, display: [], outOfSpace: false, revokeDuringSubscribe: false});
  };
  await import('./web-push.js');
});

beforeEach(async () => {
  app.reset();
  await globalThis.hookechoPlacePush('home', 'Home', 35, -97);
});

test('opt-in uploads only coordinates and revision, then retries offline deletion', async () => {
  app.field('nickname').checked = true;
  await app.field('enable').click();
  const {owner, places: [{revision}]} = app.saved();
  assert.deepEqual(app.display, [{id: 'home', revision, nickname: 'Home'}]);
  assert.deepEqual(app.requests, [{
    path: '/web-push/subscription', method: 'PUT',
    body: {owner, subscription: {endpoint: 'https://push.example/sub'}, places: [{id: 'home', lat: 35, lon: -97, revision}]},
  }]);
  await app.event('focus');
  assert.equal(app.requests.length, 1);
  app.online = false;
  await app.field('disable').click();
  assert.deepEqual(app.display, []);
  assert.deepEqual(app.closed, ['home']);
  assert.equal(app.subscription, null);
  assert.equal(globalThis.hookechoHasPlacePush(), false);
  assert.deepEqual(app.saved().places, []);
  app.online = true;
  await app.event('online');
  assert.deepEqual(app.requests.map(r => r.method), ['PUT', 'DELETE', 'DELETE']);
  assert.deepEqual(app.requests.at(-1).body, {owner});
  assert.equal(app.saved(), null);
});

test('failed registration remains pending, permission loss clears local display', async () => {
  app.failure = 'Unavailable';
  await app.field('enable').click();
  assert.match(app.field('status').textContent, /Unavailable/);
  assert.equal(app.saved().syncedAt, 0);
  app.failure = null;
  await app.event('online');
  assert.ok(app.saved().syncedAt > 0);
  app.permission = 'denied';
  await app.event('focus');
  assert.deepEqual(app.display, []);
  assert.equal(app.saved(), null);
  assert.deepEqual(app.requests.map(r => r.method), ['PUT', 'PUT', 'DELETE']);
});

test('a failed local update can retry the same marker snapshot', async () => {
  await app.field('enable').click();
  const markers = JSON.stringify([['home', 'Cabin', 35, -97]]);
  app.outOfSpace = true;
  globalThis.hookechoSyncPlacePush(markers);
  await flush();
  assert.equal(app.saved().places[0].name, 'Home');
  app.outOfSpace = false;
  globalThis.hookechoSyncPlacePush(markers);
  await flush();
  assert.equal(app.saved().places[0].name, 'Cabin');
  assert.equal(app.requests.length, 1);
});

test('losing permission during registration cannot report successful opt-in', async () => {
  app.revokeDuringSubscribe = true;
  await app.field('enable').click();
  assert.equal(app.saved(), null);
  assert.equal(globalThis.hookechoHasPlacePush(), false);
  assert.match(app.field('status').textContent, /Notifications are off/);
  assert.equal(app.field('disable').hidden, true);
});

test('losing a subscription clears the cache and withdraws the server entry', async () => {
  await app.field('enable').click();
  app.subscription = null;
  await app.event('focus');
  assert.deepEqual(app.display, []);
  assert.deepEqual(app.requests.map(r => r.method), ['PUT', 'DELETE']);
  assert.equal(app.saved(), null);
});

test('blocked permission prevents subscription and storage changes', async () => {
  app.permission = 'denied';
  await globalThis.hookechoPlacePush('work', 'Work', 36, -98);
  assert.equal(app.field('enable').disabled, true);
  await app.field('enable').click();
  assert.equal(app.writes, 0);
  assert.deepEqual(app.requests, []);
});
