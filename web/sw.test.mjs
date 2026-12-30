import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import vm from 'node:vm';

const source = await readFile(new URL('./sw.src.js', import.meta.url), 'utf8');
const html = '<html><script src="./dist/hookecho-12345678.js?boot=2"></script></html>';
const page = (body = html, status = 200) => new Response(body, {status, headers: {'content-type': 'text/html'}});
function worker(fetch) {
  const listeners = {};
  const stores = new Map();
  const storedKeys = new WeakMap();
  const key = value => typeof value === 'string' ? value : value.url;
  const caches = {
    open: async name => {
      if (!stores.has(name)) stores.set(name, new Map());
      const store = stores.get(name);
      return {
        match: async request => store.get(key(request))?.clone(),
        put: async (request, response) => {
          const copy = response.clone();
          storedKeys.set(copy, typeof request === 'string' ? {url: request, headers: new Headers()} : request);
          store.set(key(request), copy);
        },
        keys: async () => [...store.values()].map(response => storedKeys.get(response)),
        delete: async request => store.delete(key(request)),
        addAll: async paths => {
          for (const path of paths) {
            const response = await context.fetch(path);
            if (!response.ok) throw new Error('Unsuccessful precache fetch');
            store.set(path, response.clone());
          }
        },
      };
    },
    match: async request => {
      for (const store of stores.values()) {
        const hit = store.get(key(request));
        if (hit) return hit.clone();
      }
    },
    delete: async name => stores.delete(name),
  };
  const context = vm.createContext({
    __SHELL__: ['/', '/dist/hookecho-12345678.js?boot=2'],
    __PAGE_ASSETS__: ['/', '/dist/hookecho-12345678.js?boot=2'], __VERSION__: 'test',
    caches, fetch, Request, Response, Headers, URL, URLSearchParams, TextDecoder,
    self: {location: new URL('https://app.test/'), addEventListener: (name, callback) => listeners[name] = callback},
  });
  vm.runInContext(source, context);
  return {
    context, caches, stores, listeners,
    intercepts: url => {
      let intercepted = false;
      listeners.fetch({ request: { url, method: 'GET' }, respondWith: () => { intercepted = true; } });
      return intercepted;
    },
    install: () => new Promise((resolve, reject) => listeners.install({waitUntil: task => task.then(resolve, reject)})),
    navigate: () => new Promise(resolve => listeners.fetch({
      request: {url: 'https://app.test/', method: 'GET', mode: 'navigate'}, respondWith: task => resolve(task),
    })),
    tile: (id = 1, extension = 'pbf') => new Promise(resolve => listeners.fetch({
      request: {url: `https://app.test/tiles/1/2/${id}.${extension}`, method: 'GET'}, respondWith: resolve,
    })),
  };
}

test('the Broadcast desk launch stays outside the cached radar shell', () => {
  const w = worker(() => assert.fail('the browser should follow the desk redirect'));
  w.listeners.fetch({
    request: {url: 'https://app.test/broadcast/', method: 'GET', mode: 'navigate'},
    respondWith: () => assert.fail('Broadcast navigation was intercepted'),
  });
});

test('radar listings, live chunks, completed volumes and mutable latest products bypass the service worker', () => {
  const w = worker(() => { throw new Error('service worker must not fetch radar'); });
  for (const path of [
    '/proxy/unidata-nexrad-level2.s3.amazonaws.com/?list-type=2&prefix=2026/11/18/KTLX/',
    '/proxy/unidata-nexrad-level2.s3.amazonaws.com/2026/11/18/KTLX/KTLX20261118_120000_V06',
    '/proxy/unidata-nexrad-level2-chunks.s3.amazonaws.com/KTLX/42/20261118-120000-001-S',
    '/proxy/tgftp.nws.noaa.gov/SL.us008001/DF.of/DC.radar/DS.p59hi/SI.ktlx/sn.last',
    '/proxy/maps.dwd.de/geoserver/dwd/wms?SERVICE=WMS&REQUEST=GetMap&LAYERS=rv',
    '/proxy/noaa-mrms-pds.s3.amazonaws.com/CONUS/MergedReflectivityQCComposite_00.50/20261118/file.grib2.gz',
  ]) assert.equal(w.intercepts(`https://app.test${path}`), false, path);
  assert.equal(w.stores.size, 0);
});

test('install caches nested volume modules even when only the host appears in HTML', async () => {
  const w = worker(async () => page());
  w.context.__SHELL__.push('/dist/volume-app-12345678.js');
  await w.install();
  assert.ok(w.stores.get('shell-test').has('/dist/volume-app-12345678.js'));
});

test('503 and network failures preserve the installed offline app', async () => {
  const w = worker(async () => page());
  await w.install();
  w.context.fetch = async () => page('temporary outage', 503);
  assert.equal(await (await w.navigate()).text(), html);
  w.context.fetch = async () => { throw new Error('offline'); };
  assert.equal(await (await w.navigate()).text(), html);
  assert.equal(await (await (await w.caches.open('shell-test')).match('/')).text(), html);
});

test('a newer online index never replaces this version of the offline shell', async () => {
  const w = worker(async () => page());
  await w.install();
  w.context.fetch = async () => page('<html>newer app with other assets</html>');
  assert.match(await (await w.navigate()).text(), /newer app/);
  w.context.fetch = async () => { throw new Error('offline'); };
  assert.equal(await (await w.navigate()).text(), html);
});

test('an install racing a deployment rejects its mixed shell and leaves the old one intact', async () => {
  const w = worker(async () => page('<html>different bundle</html>'));
  const old = await w.caches.open('shell-old');
  await old.put('/', page('older working app'));
  await assert.rejects(w.install(), /changed during installation/);
  assert.equal(w.stores.has('shell-test'), false);
  assert.equal(await (await old.match('/')).text(), 'older working app');
});

test('updating the shell keeps the optional TinyASR pack available offline', async () => {
  const w = worker(async () => page());
  w.caches.keys = async () => [...w.stores.keys()];
  w.context.self.clients = {claim: async () => {}};
  await w.caches.open('shell-previous');
  const pack = await w.caches.open('voice-tinyasr-0b8ad96c');
  await pack.put('/voice/part', new Response('cached model'));
  await w.install();
  await new Promise((resolve, reject) =>
    w.listeners.activate({waitUntil: task => task.then(resolve, reject)}));
  assert.equal(w.stores.has('shell-previous'), false);
  assert.equal(await (await w.caches.match('/voice/part')).text(), 'cached model');
});

test('install waitUntil includes all precache writes', async () => {
  let complete;
  const pending = new Promise(resolve => complete = resolve);
  const w = worker(async () => { await pending; return page(); });
  let installed = false;
  const install = w.install().then(() => { installed = true; });
  await Promise.resolve();
  assert.equal(installed, false);
  complete();
  await install;
  assert.equal(w.stores.get('shell-test').size, 2);
});

async function finishWrites(w) {
  for (let i = 0; i < 100 && vm.runInContext('pendingTileWrites', w.context); i++) {
    await new Promise(resolve => setTimeout(resolve, 5));
  }
  assert.equal(vm.runInContext('pendingTileWrites', w.context), 0);
}

test('slow storage admits a bounded number of copies without delaying map responses', async () => {
  let copies = 0, release;
  const stalled = new Promise(resolve => release = resolve);
  const w = worker(async () => {
    const response = new Response('tile');
    const clone = response.clone.bind(response);
    response.clone = () => { copies++; return clone(); };
    return response;
  });
  const open = w.caches.open;
  w.caches.open = async name => { await stalled; return open(name); };
  const displayed = await Promise.all(Array.from({length: 100}, (_, id) => w.tile(id).then(r => r.text())));
  assert.ok(displayed.every(body => body === 'tile'));
  assert.equal(copies, 8);
  assert.equal(vm.runInContext('pendingTileWrites', w.context), 8);
  release();
  await finishWrites(w);
  assert.equal(w.stores.get('tiles-v3').size, 8);
  await (await w.tile(200)).text();
  await finishWrites(w);
  assert.equal(w.stores.get('tiles-v3').size, 9);
});

test('restarting over new tiles needs no response reads and only legacy tiles need a lookup', async () => {
  const w = worker(async () => new Response('data'));
  const cache = await w.caches.open('tiles-v3');
  const sizes = () => vm.runInContext('[...tileSizes.values()]', w.context);
  const index = async expected => {
    const reads = [];
    await w.context.indexTiles({...cache, match: key => { reads.push(key.url); return cache.match(key); }});
    assert.deepEqual(reads, expected);
  };
  await w.tile(1);
  await finishWrites(w);
  await index([]);
  await cache.put('legacy', new Response('old', {headers: {'x-hookecho-cache-bytes': '3'}}));
  await w.tile(2);
  await finishWrites(w);
  await index(['legacy']);
  assert.deepEqual([...sizes()], [4, 3, 4]);
  assert.equal(vm.runInContext('tileBytesUsed', w.context), 11);
});

test('tile metadata loads in bounded batches and eviction follows storage order', async () => {
  const w = worker(async () => new Response('next'));
  const cache = await w.caches.open('tiles-v3');
  const url = i => `https://app.test/tiles/1/2/${i}.pbf`;
  // The first 32 keys account for exactly 250 MiB without allocating that much memory.
  for (let i = 0; i < 32; i++) {
    await cache.put(url(i), new Response('tile', {
      headers: {'x-hookecho-cache-bytes': String((i < 31 ? 8 : 2) * 1024 * 1024)},
    }));
  }
  await cache.put(url(32), new Response('no metadata'));
  let reading = 0, peak = 0;
  w.caches.open = async () => ({
    ...cache,
    async match(key) {
      peak = Math.max(peak, ++reading);
      // Responses can arrive in reverse order.
      if (key.url === url(0)) await new Promise(resolve => setImmediate(resolve));
      const value = await cache.match(key);
      reading--;
      return value;
    },
  });
  await (await w.tile(33)).text();
  await finishWrites(w);
  assert.ok(peak > 1 && peak <= 8, `concurrent cache reads: ${peak}`);
  assert.deepEqual([...w.stores.get('tiles-v3').keys()],
    [...Array.from({length: 31}, (_, i) => url(i + 1)), url(33)]);
});

test('failed tile scans and writes leave quota accounting retryable', async () => {
  const w = worker(async () => new Response('next'));
  const cache = await w.caches.open('tiles-v3');
  const quota = 250 * 1024 * 1024;
  // The mocked cache needs only the size headers for this test.
  await cache.put('oldest', new Response('a', {headers: {'x-hookecho-cache-bytes': '4'}}));
  await cache.put('next', new Response('b', {headers: {'x-hookecho-cache-bytes': String(quota - 4)}}));
  let failRead = true, failWrite = true;
  w.caches.open = async () => ({
    ...cache,
    async match(key) {
      if (failRead && key.url === 'next') throw new Error('read failed');
      return cache.match(key);
    },
    async put(...args) {
      if (failWrite) throw new Error('write failed');
      return cache.put(...args);
    },
  });
  async function attempt() {
    await (await w.tile(1)).text();
    await finishWrites(w);
    return [...w.stores.get('tiles-v3').keys()];
  }
  assert.deepEqual(await attempt(), ['oldest', 'next']);
  failRead = false;
  assert.deepEqual(await attempt(), ['next']);
  failWrite = false;
  const url = 'https://app.test/tiles/1/2/1.pbf';
  assert.deepEqual(await attempt(), ['next', url]);
  // The page may discard a corrupt tile outside the worker. A replacement
  // of the same size must not count twice or evict the other tile.
  await cache.delete(url);
  assert.deepEqual(await attempt(), ['next', url]);
});

test('oversized bodies with and without content-length are displayed but not cached', async () => {
  const bytes = new Uint8Array(8 * 1024 * 1024 + 1);
  for (const headers of [{}, {'content-length': String(bytes.length)}]) {
    const w = worker(async () => new Response(bytes, {headers}));
    assert.equal((await (await w.tile()).arrayBuffer()).byteLength, bytes.length);
    await finishWrites(w);
    assert.equal(w.stores.get('tiles-v3')?.size ?? 0, 0);
  }
});

test('a failed cache write releases its slot and later tiles can be cached', async () => {
  const w = worker(async () => new Response('tile'));
  const open = w.caches.open;
  let fail = true;
  w.caches.open = async name => {
    if (fail) throw new Error('storage unavailable');
    return open(name);
  };
  assert.equal(await (await w.tile()).text(), 'tile');
  await finishWrites(w);
  fail = false;
  await (await w.tile(2)).text();
  await finishWrites(w);
  assert.equal(w.stores.get('tiles-v3').size, 1);
});

test('partial tile responses cannot poison the complete-tile cache', async () => {
  const w = worker(async () => new Response('part', {status: 206, headers: {'content-range': 'bytes 0-3/8'}}));
  const response = await w.tile();
  assert.equal(response.status, 206);
  assert.equal(await response.text(), 'part');
  await finishWrites(w);
  assert.equal(w.stores.get('tiles-v3')?.size ?? 0, 0);
});

test('maintenance HTML never prevents a raster or vector tile from recovering', async () => {
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+j9n0AAAAASUVORK5CYII=', 'base64');
  const pbf = Uint8Array.of(0x1a, 0x07, 0x0a, 0x03, 0x6c, 0x61, 0x79, 0x78, 0x02);
  for (const [extension, tile] of [['png', png], ['pbf', pbf]]) {
    for (const contentType of ['text/html; charset=utf-8', 'application/octet-stream']) {
      let requests = 0;
      const w = worker(async () => ++requests === 1
        ? new Response('  <!DOCTYPE html><title>Maintenance</title>', {headers: {'content-type': contentType}})
        : new Response(tile));
      assert.match(await (await w.tile(1, extension)).text(), /Maintenance/);
      await finishWrites(w);
      assert.equal(w.stores.get('tiles-v3')?.size ?? 0, 0);
      assert.deepEqual(new Uint8Array(await (await w.tile(1, extension)).arrayBuffer()), new Uint8Array(tile));
      await finishWrites(w);
      assert.deepEqual(new Uint8Array(await (await w.tile(1, extension)).arrayBuffer()), new Uint8Array(tile));
      assert.equal(requests, 2);
    }
  }
});

test('closed-tab push validates the current official message, consent and expiry before displaying', async () => {
  let current = 'urn:oid:1.2';
  const w = worker(async url => {
    assert.equal(new URL(url, 'https://app.test/').pathname, '/web-push/current');
    return Response.json({bulletin: current});
  });
  const deliveries = [];
  w.context.self.registration = {getNotifications: async () => [], showNotification: async (...args) => deliveries.push(args)};
  w.context.AbortSignal = AbortSignal;
  const policy = await w.caches.open('hookecho-web-push-v1');
  await policy.put('/web-push/local-state', Response.json([{id: 'somewhere', revision: 'v1', nickname: ''}]));
  const value = {incident: 'urn:oid:1.1', bulletin: current, tag: '0'.repeat(32),
    validUntil: Date.now() + 60000, expires: Date.now() + 100000, hazard: 'Tornado Warning',
    places: [{id: 'somewhere', revision: 'v1'}], change: 'Warning'};
  const push = payload => new Promise(resolve => w.listeners.push({
    data: {json: () => payload}, waitUntil: resolve,
  }));
  await push(value);
  assert.equal(deliveries[0][0], 'Tornado Warning — one of your saved places');
  await policy.put('/web-push/local-state', Response.json([{id: 'somewhere', revision: 'v1', nickname: 'Cabin'}]));
  await push(value);
  assert.equal(deliveries[1][0], 'Tornado Warning — Cabin');
  w.context.self.registration.getNotifications = async () => [{data: {bulletin: value.bulletin}}];
  await push(value);
  w.context.self.registration.getNotifications = async () => [{data: deliveries.at(-1)[1].data}];
  await push(value);
  assert.equal(deliveries.length, 2);
  await policy.put('/web-push/local-state', Response.json([{id: 'somewhere', revision: 'v2', nickname: 'Home'}]));
  const updated = {...value, places: [{id: 'somewhere', revision: 'v2'}], change: 'Newly covered place'};
  await push(updated);
  await push(updated);
  assert.equal(deliveries.length, 3);
  await policy.put('/web-push/local-state', Response.json([{id: 'somewhere', revision: 'v1', nickname: 'Cabin'}]));
  w.context.self.registration.getNotifications = async () => [];
  await push({...value, validUntil: Date.now() - 1});
  await push({...value, places: [{id: 'somewhere', revision: 'old'}]});
  w.context.Notification = {permission: 'denied'};
  await push(value);
  w.context.Notification.permission = 'granted';
  current = null;
  await push(value);
  assert.equal(deliveries.length, 3);
  assert.equal(w.intercepts('https://app.test/web-push/local-state'), false);
  assert.equal(w.intercepts('https://app.test/web-push/config'), false);
});

test('push notification clicks use the official bulletin query, with offline navigation available', async () => {
  const w = worker(async () => page());
  const windows = [];
  w.context.self.clients = {
    matchAll: async () => [],
    openWindow: async url => windows.push(url),
  };
  let closed = false;
  const click = data => new Promise(resolve => w.listeners.notificationclick({
    notification: {data, close: () => { closed = true; }}, waitUntil: resolve,
  }));
  await click({hookechoPush: true, bulletin: 'urn:oid:1.2'});
  assert.equal(closed, true);
  assert.deepEqual(windows, ['https://app.test/?bulletin=urn%3Aoid%3A1.2']);
  assert.equal(w.intercepts('https://app.test/?bulletin=urn%3Aoid%3A1.2'), true);
});

test('updating an existing Family Hub worker does not re-download the full viewer', async () => {
  for (const [ua, expected] of [
    ['Tizen 6.0; SAMSUNG Family Hub 9.0', []],
    ['Android; SamsungBrowser/26.0', ['/', '/dist/hookecho-12345678.js?boot=2']],
  ]) {
    const downloads = [];
    const w = worker(async path => { downloads.push(path); return page(); });
    w.context.self.navigator = { userAgent: ua };
    await w.install();
    assert.deepEqual(downloads, expected);
  }
});
