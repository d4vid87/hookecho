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

test('push retries transient failures only within the original lifetime', async () => {
  let calls = 0;
  const w = worker(async () => {
    calls++;
    if (calls === 1) throw Error('offline');
    if (calls === 2) return new Response(null, {status: 503});
    return Response.json({bulletin: 'active'});
  });
  let now = Date.now();
  w.context.AbortSignal = AbortSignal;
  w.context.Date = {now: () => now};
  w.context.setTimeout = (fn, delay) => { now += delay; fn(); };
  const warning = {incident: 'storm', bulletin: 'active', expires: now + 60000, validUntil: now + 30000};
  assert.equal(await w.context.currentBulletin(warning), true);
  assert.equal(calls, 3);
  assert.equal(await w.context.currentBulletin({...warning, bulletin: 'cancelled'}), false);
  assert.equal(calls, 4);
  calls = 0;
  assert.equal(await w.context.currentBulletin({...warning, expires: now + 100}), false);
  assert.equal(calls, 1);
  w.context.fetch = async () => { calls++; throw Error('offline'); };
  assert.equal(await w.context.currentBulletin(warning), false);
  assert.equal(calls, 4);
});

test('concurrent push retries display once and recheck expiry and consent before display', async () => {
  for (const scenario of ['overlap', 'expired', 'revoked', 'reset during lookup', 'removed', 'removed during lookup']) {
    let now = Date.now(), requests = 0;
    const displayed = [];
    const w = worker(async () => {
      if (++requests <= 2) return new Response(null, {status: 503});
      if (scenario === 'expired') now += 31000;
      if (scenario === 'revoked') w.context.Notification.permission = 'denied';
      if (scenario === 'removed') await policy.delete('/web-push/local-state');
      return Response.json({bulletin:'active'});
    });
    const policy = await w.caches.open('hookecho-web-push-v1');
    const places = [{id:'a',revision:'1'}];
    await policy.put('/web-push/local-state', Response.json(places));
    w.context.self.registration = {
      getNotifications: async () => {
        if (scenario === 'reset during lookup') w.context.Notification.permission = 'default';
        if (scenario === 'removed during lookup') await policy.delete('/web-push/local-state');
        return displayed.slice();
      },
      showNotification: async (_, options) => { await Promise.resolve(); displayed.push(options); },
    };
    w.context.AbortSignal = AbortSignal;
    w.context.Notification = {permission:'granted'};
    w.context.Date = class extends Date { static now() { return now; } };
    w.context.setTimeout = (fn, delay) => { now += delay; queueMicrotask(fn); };
    const value = {incident:'storm', bulletin:'active', tag:'a'.repeat(32), hazard:'Tornado Warning',
      change:'Updated instructions', places, expires:now+60000, validUntil:now+30000};
    const push = () => new Promise(resolve => w.listeners.push({data:{json:()=>value},waitUntil:resolve}));
    await Promise.all([push(), push()]);
    assert(requests >= 3);
    assert.equal(displayed.length, scenario === 'overlap' ? 1 : 0, scenario);
  }
});

test('a newer confirmation supersedes a delayed push even when its delivery window closes', async () => {
  for (const expired of [false, true]) {
    let now = Date.now();
    const delayed = Promise.withResolvers();
    const started = Promise.withResolvers();
    const displayed = [];
    const w = worker(async url => {
      if (new URL(url, 'https://app.test/').searchParams.get('bulletin') === 'old') {
        started.resolve();
        await delayed.promise;
        return Response.json({bulletin:'old'});
      }
      if (expired) now += 31000;
      return Response.json({bulletin:'new'});
    });
    w.context.Date = class extends Date { static now() { return now; } };
    w.context.AbortSignal = AbortSignal;
    w.context.self.registration = {
      getNotifications: async () => displayed.slice(-1),
      showNotification: async (_, options) => displayed.push(options),
    };
    const places = [{id:'a',revision:'1'}];
    const policy = await w.caches.open('hookecho-web-push-v1');
    await policy.put('/web-push/local-state', Response.json(places));
    const value = {incident:'storm', tag:'a'.repeat(32), hazard:'Tornado Warning',
      places, expires:now+60000, validUntil:now+30000};
    const push = bulletin => new Promise(resolve => w.listeners.push({
      data:{json:()=>({...value, bulletin, validUntil:bulletin === 'old' ? value.expires : value.validUntil})}, waitUntil:resolve,
    }));
    const first = push('old');
    await started.promise;
    const second = push('new');
    await new Promise(resolve => setImmediate(resolve));
    delayed.resolve();
    await Promise.all([first, second]);
    assert.deepEqual(displayed.map(item => item.data.bulletin), expired ? [] : ['new']);
    assert.equal(vm.runInContext('pendingDisplays.size', w.context), 0);
  }
});

test('a short-lived update displays while a prior validation is stalled, even with a later stale delivery', async () => {
  let now = Date.now();
  const blocked = Promise.withResolvers();
  const started = Promise.withResolvers();
  const displayed = [];
  let oldCalls = 0;
  const w = worker(async url => {
    const id = new URL(url, 'https://app.test/').searchParams.get('bulletin');
    if (id === 'old') {
      if (++oldCalls > 1) return Response.json({bulletin:null});
      started.resolve();
      await blocked.promise;
    }
    return Response.json({bulletin:id});
  });
  w.context.AbortSignal = AbortSignal;
  w.context.Date = class extends Date { static now() { return now; } };
  w.context.self.registration = {
    getNotifications: async () => displayed.slice(-1),
    showNotification: async (_, options) => displayed.push(options),
  };
  const places = [{id:'a', revision:'1'}];
  const policy = await w.caches.open('hookecho-web-push-v1');
  await policy.put('/web-push/local-state', Response.json(places));
  const push = (bulletin, ttl) => new Promise(resolve => w.listeners.push({
    data:{json:()=>({incident:'storm', bulletin, tag:'a'.repeat(32), hazard:'Tornado Warning',
      places, expires:now+60000, validUntil:now+ttl})}, waitUntil:resolve,
  }));
  const first = push('old', 30000);
  await started.promise;
  const second = push('new', 1000);
  const stale = push('old', 30000);
  await new Promise(resolve => setImmediate(resolve));
  now += 2000;
  blocked.resolve();
  await Promise.all([first, second, stale]);
  assert.deepEqual(displayed.map(item => item.data.bulletin), ['new']);
  assert.equal(vm.runInContext('pendingDisplays.size', w.context), 0);
});

test('a later inactive result invalidates only earlier deliveries of that bulletin', async () => {
  for (const stage of ['validation', 'lookup']) {
    const blocked = Promise.withResolvers();
    const started = Promise.withResolvers();
    const displayed = [];
    let calls = 0;
    const wait = async () => { started.resolve(); await blocked.promise; };
    const w = worker(async () => {
      const call = ++calls;
      if (call === 1 && stage === 'validation') await wait();
      return Response.json({bulletin: call === 2 ? null : 'storm'});
    });
    w.context.AbortSignal = AbortSignal;
    w.context.self.registration = {
      getNotifications: async () => {
        if (stage === 'lookup') await wait();
        return displayed.slice();
      },
      showNotification: async (_, options) => displayed.push(options),
    };
    const places = [{id:'a',revision:'1'}];
    const policy = await w.caches.open('hookecho-web-push-v1');
    await policy.put('/web-push/local-state', Response.json(places));
    const value = {incident:'event', bulletin:'storm', tag:'a'.repeat(32), hazard:'Tornado Warning',
      places, expires:Date.now()+60000, validUntil:Date.now()+30000};
    const push = () => new Promise(resolve => w.listeners.push({data:{json:()=>value},waitUntil:resolve}));
    const first = push();
    await started.promise;
    await push();
    blocked.resolve();
    await first;
    assert.equal(displayed.length, 0, stage);
    await push();
    assert.equal(displayed.length, 1);
    assert.equal(vm.runInContext('pendingDisplays.size', w.context), 0);
  }
});

test('a retry from an earlier push can invalidate a later delivery during lookup', async () => {
  const retry = Promise.withResolvers();
  const lookup = Promise.withResolvers();
  const resume = Promise.withResolvers();
  let requests = 0;
  const displayed = [];
  const w = worker(async () => {
    if (++requests === 1) return new Response(null, {status:503});
    return Response.json({bulletin:requests === 2 ? 'active' : null});
  });
  w.context.AbortSignal = AbortSignal;
  w.context.setTimeout = fn => retry.resolve(fn);
  w.context.self.registration = {
    getNotifications: async () => { lookup.resolve(); await resume.promise; return []; },
    showNotification: async (_, options) => displayed.push(options),
  };
  const places = [{id:'a',revision:'1'}];
  const policy = await w.caches.open('hookecho-web-push-v1');
  await policy.put('/web-push/local-state', Response.json(places));
  const value = {incident:'event', bulletin:'active', tag:'a'.repeat(32), hazard:'Tornado Warning',
    places, expires:Date.now()+60000, validUntil:Date.now()+30000};
  const push = () => new Promise(resolve => w.listeners.push({data:{json:()=>value},waitUntil:resolve}));
  const first = push();
  const fire = await retry.promise;
  const second = push();
  await lookup.promise;
  fire();
  await first;
  resume.resolve();
  await second;
  assert.equal(requests, 3);
  assert.equal(displayed.length, 0);
  assert.equal(vm.runInContext('pendingDisplays.size', w.context), 0);
});

test('the newest confirmed retry wins even when an older bulletin arrived later', async () => {
  for (const delayed of [false, true]) {
    const retry = Promise.withResolvers();
    const blocked = Promise.withResolvers();
    const started = Promise.withResolvers();
    const displayed = [];
    let requests = 0;
    const w = worker(async url => {
      if (++requests === 1) throw Error('offline');
      const bulletin = new URL(url, 'https://app.test').searchParams.get('bulletin');
      if (bulletin === 'older' && delayed) {
        started.resolve();
        await blocked.promise;
      }
      return Response.json({bulletin});
    });
    w.context.AbortSignal = AbortSignal;
    w.context.setTimeout = fn => retry.resolve(fn);
    w.context.self.registration = {
      getNotifications: async () => displayed.slice(-1),
      showNotification: async (_, options) => displayed.push(options),
    };
    const places = [{id:'a',revision:'1'}];
    const policy = await w.caches.open('hookecho-web-push-v1');
    await policy.put('/web-push/local-state', Response.json(places));
    const push = bulletin => new Promise(resolve => w.listeners.push({
      data:{json:()=>({incident:'storm', bulletin, tag:'a'.repeat(32), hazard:'Tornado Warning',
        places, expires:Date.now()+60000, validUntil:Date.now()+30000})}, waitUntil:resolve,
    }));
    const recent = push('newer');
    const fire = await retry.promise;
    const old = push('older');
    await (delayed ? started.promise : old);
    fire();
    await recent;
    blocked.resolve();
    await old;
    assert.equal(requests, 3);
    assert.equal(displayed.at(-1)?.data.bulletin, 'newer');
    if (delayed) assert.equal(displayed.length, 1);
    assert.equal(vm.runInContext('pendingDisplays.size', w.context), 0);
  }
});
