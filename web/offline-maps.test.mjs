import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import vm from 'node:vm';
import { webcrypto } from 'node:crypto';

const rust = await readFile(new URL('../crates/hookecho/src/offline.rs', import.meta.url), 'utf8');
const bridge = rust.match(/inline_js = r#"([\s\S]*?)"#/)[1].replaceAll('export ', '');

const legacy = 'hookecho-offline-maps-v1';
const oldTile = 'https://app.test/proxy/old-tile';
const newTile = 'https://app.test/proxy/new-tile';

function storage({ available = 1e9, failWrite = false, areas = new Map(), manifest = null } = {}) {
  let persistent = false;
  const context = vm.createContext({
    Uint8Array, Response, crypto: webcrypto,
    localStorage: { getItem: () => manifest },
    navigator: { storage: {
      estimate: async () => ({ quota: available, usage: 0 }),
      persist: async () => { persistent = true; return true; },
    } },
    caches: {
      keys: async () => [...areas.keys()],
      match: async (key, { cacheName }) => areas.get(cacheName)?.get(key)?.clone(),
      open: async (name) => ({
        keys: async () => [...(areas.get(name)?.keys() ?? [])],
        put: async (key, response) => {
          if (failWrite) throw new Error('QuotaExceededError');
          if (!areas.has(name)) areas.set(name, new Map());
          areas.get(name).set(key, response);
        },
      }),
      delete: async (name) => areas.delete(name),
    },
  });
  vm.runInContext(bridge, context);
  return { context, areas, persistent: () => persistent };
}

test('staging a replacement leaves the old area available when a write fails', async () => {
  const { context, areas } = storage({ failWrite: true });
  areas.set(legacy, new Map([[oldTile, new Response('saved')]]));
  const replacement = context.offlineNewCache();
  await context.offlinePrepare(21, legacy);
  await assert.rejects(context.offlineWrite(replacement, newTile, new Uint8Array([1])), /QuotaExceededError/);
  await context.offlineDrop(replacement);
  const reopened = storage({ areas }).context;
  assert.ok(await reopened.offlineRead(legacy, oldTile, 1024), 'old area must survive a failed replacement');
  assert.equal(await reopened.offlineRead(legacy, newTile, 1024), null);
});

test('saved tiles can be read without fetch, and missing tiles remain missing', async () => {
  const { context, persistent } = storage();
  const replacement = context.offlineNewCache();
  await context.offlinePrepare(300, legacy);
  assert.equal(persistent(), true);
  await context.offlineWrite(replacement, newTile, new Uint8Array([1, 2, 3]));
  assert.deepEqual(await context.offlineRead(replacement, newTile, 1024), new Uint8Array([1, 2, 3]));
  assert.equal(await context.offlineRead(replacement, oldTile, 1024), null);
});

test('a lost staged tile prevents the replacement from being published', async () => {
  const { context, areas } = storage();
  const replacement = context.offlineNewCache();
  await context.offlineWrite(replacement, newTile, new Uint8Array([1]));
  await context.offlineComplete(replacement, 1);
  areas.get(replacement).delete(newTile);
  await assert.rejects(context.offlineComplete(replacement, 1), /staged tiles are missing/);
});

test('a cancelled replacement can be discarded independently', async () => {
  const { context, areas } = storage();
  areas.set(legacy, new Map([[oldTile, new Response('saved')]]));
  const replacement = context.offlineNewCache();
  await context.offlinePrepare(200, legacy);
  await context.offlineWrite(replacement, oldTile, new Uint8Array([99]));
  await context.offlineDrop(replacement);
  assert.deepEqual(await context.offlineRead(legacy, oldTile, 1024), new TextEncoder().encode('saved'));
  assert.equal(await context.offlineRead(replacement, oldTile, 1024), null);
});

test('a later download cleans abandoned staging, preserving the published map', async () => {
  const published = `${legacy}-1000-published`;
  const abandoned = `${legacy}-1000-abandoned`;
  const { context, areas } = storage({ manifest: JSON.stringify({ cache_name: published }) });
  areas.set(published, new Map([[oldTile, new Response('saved')]]));
  areas.set(abandoned, new Map([[newTile, new Response('partial')]]));
  const replacement = context.offlineNewCache();
  await context.offlinePrepare(200, legacy);
  await context.offlineWrite(replacement, newTile, new Uint8Array([99]));
  assert.equal(areas.has(abandoned), false);
  assert.ok(await context.offlineRead(published, oldTile, 1024));
  assert.deepEqual(await context.offlineRead(replacement, newTile, 1024), new Uint8Array([99]));
});

test('quota preflight leaves the previous saved cache intact', async () => {
  const { context, areas } = storage({ available: 20 });
  areas.set(legacy, new Map([[oldTile, new Response('saved')]]));
  await assert.rejects(context.offlinePrepare(21, legacy), /Not enough browser storage/);
  assert.equal(areas.size, 1);
});

test('corrupt tiles are removed from map caches without touching the app shell', async () => {
  const removed = [];
  const context = vm.createContext({
    caches: {
      keys: async () => ['hookecho-offline-maps-v1', 'tiles-v2', 'shell-current'],
      open: async (name) => ({ delete: async (url) => removed.push([name, url]) }),
    },
  });
  vm.runInContext(bridge, context);
  await context.offlineDelete(legacy, 'https://app.test/proxy/tile');
  assert.deepEqual(removed, [
    ['hookecho-offline-maps-v1', 'https://app.test/proxy/tile'],
    ['tiles-v2', 'https://app.test/proxy/tile'],
  ]);
});

test('tile cache migration clears previous entries and preserves explicitly saved maps', async () => {
  const source = await readFile(new URL('./sw.src.js', import.meta.url), 'utf8');
  const kept = 'hookecho-offline-maps-v1';
  const listeners = {};
  const deleted = [];
  const context = vm.createContext({
    __SHELL__: [], __PAGE_ASSETS__: [], __VERSION__: 'test',
    caches: { keys: async () => [kept, kept + '-generation', 'tiles-v2', 'tiles-v3', 'shell-test', 'shell-old'], delete: async (name) => deleted.push(name) },
    self: { addEventListener: (event, callback) => listeners[event] = callback, clients: { claim() {} } },
  });
  vm.runInContext(source, context);
  await new Promise((resolve, reject) => listeners.activate({ waitUntil: (promise) => promise.then(resolve, reject) }));
  assert.deepEqual(deleted, ['tiles-v2', 'shell-old']);
});
