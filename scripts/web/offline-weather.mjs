// Real IndexedDB regression tests against the Rust weather-pack implementation, without app UI.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import fs from 'node:fs/promises';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import puppeteer from 'puppeteer';

const root = fileURLToPath(new URL('../../', import.meta.url));
const scratch = process.env.HOOKECHO_WEATHER_HARNESS ?? await fs.mkdtemp(path.join(os.tmpdir(), 'hookecho-weather-'));
const target = process.env.CARGO_TARGET_DIR ?? path.join(root, 'target');
const bindgen = process.env.WASM_BINDGEN ?? 'wasm-bindgen';
await fs.mkdir(path.join(scratch, 'src'), {recursive: true});
await fs.mkdir(path.join(scratch, 'pkg'), {recursive: true});
if (!process.env.HOOKECHO_WEATHER_SKIP_BUILD) {
  const cargo = await fs.readFile(path.join(root, 'Cargo.toml'), 'utf8');
  // Cargo only applies patches from the workspace root. The audit is its own
  // workspace and resolves native dependencies even when building for wasm.
  const patches = cargo.split(/(?=^\[)/m).find(section => section.startsWith('[patch.crates-io]'));
  assert(patches, 'Missing workspace [patch.crates-io] section');
  const auditPatches = patches.replace(/\bpath\s*=\s*"([^"]+)"/g,
    (_, relative) => `path = ${JSON.stringify(path.resolve(root, relative))}`);
  const profiles = cargo.slice(cargo.indexOf('[profile.release]'), cargo.indexOf('[workspace.package]'));
  await fs.writeFile(path.join(scratch, 'Cargo.toml'), `[package]
name = "hookecho-weather-audit"
version = "0.0.0"
edition = "2021"
[lib]
crate-type = ["cdylib"]
[dependencies]
hookecho = { path = ${JSON.stringify(path.join(root, 'crates/hookecho'))} }
wxdata = { path = ${JSON.stringify(path.join(root, 'crates/wxdata'))} }
wasm-bindgen = "0.2"
wasm-bindgen-futures = "0.4"
serde_json = "1"
chrono = "0.4"
[workspace]
${auditPatches}
${profiles}`);
  await fs.copyFile(path.join(root, 'Cargo.lock'), path.join(scratch, 'Cargo.lock'));
  await fs.copyFile(new URL('./fixtures/offline-weather.rs', import.meta.url), path.join(scratch, 'src/lib.rs'));
  execFileSync('cargo', ['build', '--offline', '--profile', 'web', '--target', 'wasm32-unknown-unknown',
    '--manifest-path', path.join(scratch, 'Cargo.toml'), '--target-dir', target], {
    stdio: 'inherit',
    env: {...process.env, RUSTFLAGS: (process.env.RUSTFLAGS ?? '').includes('getrandom_backend')
      ? process.env.RUSTFLAGS : `${process.env.RUSTFLAGS ?? ''} --cfg getrandom_backend="wasm_js"`},
  });
  execFileSync(bindgen, [path.join(target, 'wasm32-unknown-unknown/web/hookecho_weather_audit.wasm'),
    '--target', 'web', '--out-dir', path.join(scratch, 'pkg')], {stdio: 'inherit'});
}
const testVolume = 'KDMX20261019_170000_V06';
const radarFixture = await fs.readFile(path.join(root, 'crates/wxdata/tests/data/kdmx-one-sweep.bin'));
let radarRequests = 0;
let radarAvailable = false;
const server = http.createServer(async (request, response) => {
  const pathname = new URL(request.url, 'http://localhost').pathname;
  if (pathname === '/') { response.end('<!doctype html><title>Weather pack regression</title>'); return; }
  if (pathname.startsWith('/proxy/') && pathname.endsWith(testVolume)) {
    radarRequests += 1;
    response.writeHead(radarAvailable ? 200 : 503).end(radarAvailable ? radarFixture : '');
    return;
  }
  const name = path.resolve(scratch, 'pkg', `.${pathname}`);
  if (!name.startsWith(path.join(scratch, 'pkg') + path.sep)) { response.writeHead(403).end(); return; }
  try {
    response.setHeader('content-type', name.endsWith('.wasm') ? 'application/wasm' : 'text/javascript');
    response.end(await fs.readFile(name));
  } catch { response.writeHead(404).end(); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
let browser;
try {
  browser = await puppeteer.launch({executablePath: process.env.CHROME_BIN ?? puppeteer.executablePath(), headless: true, args: ['--no-sandbox']});
  const page = await browser.newPage();
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  await page.evaluate(async name => {
    const api = await import('/hookecho_weather_audit.js');
    await api.default();
    globalThis.weatherHarness = api;
    await api.save_pack('2026-10-19', JSON.stringify([name]), '[]');
  }, testVolume);
  const failedRepair = await page.evaluate(name => weatherHarness.fetch_volume(name).then(
    () => null, error => String(error)), testVolume);
  assert.ok(failedRepair?.includes(testVolume), 'failed repair must identify the damaged frame');
  assert.equal(radarRequests, 1, 'the damaged volume must trigger one online retry');
  radarAvailable = true;
  await page.evaluate(name => weatherHarness.fetch_volume(name), testVolume);
  await page.setOfflineMode(true);
  try {
    await page.evaluate(name => weatherHarness.fetch_volume(name), testVolume);
  } finally {
    await page.setOfflineMode(false);
  }
  await page.evaluate(() => weatherHarness.delete_pack('2026-10-19'));
  assert.equal(radarRequests, 2, 'a repaired volume must play from IndexedDB without another request');
  console.log('Damaged Level II volume recovered and replayed from IndexedDB');

  const checks = await page.evaluate(async () => {
    const api = await import('/hookecho_weather_audit.js');
    await api.default();
    const check = (value, message) => { if (!value) throw new Error(message); };
    const records = async (database, storeName) => {
      const db = await new Promise((resolve, reject) => {
        const request = indexedDB.open(database);
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
      });
      try {
        const store = db.transaction(storeName).objectStore(storeName);
        const requests = [store.getAllKeys(), store.getAll()];
        const values = await Promise.all(requests.map(request => new Promise((resolve, reject) => {
          request.onsuccess = () => resolve(request.result);
          request.onerror = () => reject(request.error);
        })));
        return Object.fromEntries(values[0].map((key, index) => [key, values[1][index]]));
      } finally { db.close(); }
    };
    const volumes = () => records('hookecho-packs', 'volumes');
    const metadata = async () => Object.fromEntries(Object.entries(await records('hookecho-objects', 'meta')).map(([key, value]) => [key, JSON.parse(value)]));
    const save = (date, names, satellites = []) => api.save_pack(date, JSON.stringify(names), JSON.stringify(satellites));
    for (const key of ['shared', 'old', 'new']) await api.seed_object(key);
    await save('2026-05-20', ['A', 'B'], ['shared', 'old']);
    await new Promise((resolve, reject) => {
      const open = indexedDB.open('hookecho-packs');
      open.onsuccess = () => {
        const db = open.result;
        const tx = db.transaction('volumes', 'readwrite');
        tx.objectStore('volumes').put(new Uint8Array([0]), 'legacy-orphan');
        tx.oncomplete = () => { db.close(); resolve(); };
        tx.onabort = () => { db.close(); reject(tx.error); };
      };
      open.onerror = () => reject(open.error);
    });
    await save('2026-05-21', ['B', 'D'], ['shared']);
    await save('2026-05-20', ['B', 'C'], ['new']);
    check(Object.keys(await volumes()).sort().join() === 'B,C,D', 'replacement leaked superseded volume A');
    let meta = await metadata();
    check(!meta.old.pinned && meta.shared.pinned && meta.new.pinned, 'replacement released shared pins or retained old pin');
    await api.delete_pack('2026-05-20');
    check(Object.keys(await volumes()).sort().join() === 'B,D', 'delete removed shared volume or retained unused volumes');
    meta = await metadata();
    check(!meta.new.pinned && meta.shared.pinned, 'delete broke shared weather ownership');

    await save('2026-05-20', ['A'], ['old']);
    const originalPut = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function (...args) {
      const result = originalPut.apply(this, args);
      if (this.name === 'packs') this.transaction.abort(); // Quota-style abort after writes were queued.
      return result;
    };
    let failed = false;
    try { await save('2026-05-20', ['B'], ['new']); } catch { failed = true; }
    finally { IDBObjectStore.prototype.put = originalPut; }
    check(failed, 'injected transaction abort was reported as success');
    check(Object.keys(await volumes()).sort().join() === 'A,B,D', 'aborted replacement changed the old radar files');
    const manifests = await records('hookecho-packs', 'packs');
    check(JSON.parse(manifests['KTLX-2026-05-20']).volumes.join() === 'A', 'aborted replacement changed the manifest');
    meta = await metadata();
    check(meta.old.pinned && meta.shared.pinned && !meta.new.pinned, 'rollback changed old pins or leaked new pin');

    for (const mode of ['pin-abort', 'cancel']) {
      IDBObjectStore.prototype.put = function (...args) {
        const result = originalPut.apply(this, args);
        if (mode === 'pin-abort' && this.name === 'meta') {
          const item = JSON.parse(args[0]);
          if (item.key === 'new' && item.pinned) this.transaction.abort();
        }
        if (mode === 'cancel' && this.name === 'volumes') api.cancel_save();
        return result;
      };
      let rejected = false;
      try { await save('2026-05-20', ['B'], ['new']); } catch { rejected = true; }
      finally { IDBObjectStore.prototype.put = originalPut; }
      check(rejected, `${mode} was reported as a saved pack`);
      check(Object.keys(await volumes()).sort().join() === 'A,B,D', `${mode} changed previous radar files`);
      const state = await metadata();
      check(state.old.pinned && state.shared.pinned && !state.new.pinned, `${mode} changed old pins or leaked a new pin`);
    }

    let blobReads = 0;
    const originalGet = IDBObjectStore.prototype.get;
    IDBObjectStore.prototype.get = function (...args) {
      if (this.name === 'data') blobReads += 1;
      return originalGet.apply(this, args);
    };
    try { await save('2026-05-22', ['E']); }
    finally { IDBObjectStore.prototype.get = originalGet; }
    check(blobReads === 0, 'manifest accounting read existing satellite blobs');
    check(JSON.parse(await api.ready()).every(Boolean), 'readiness validation lost existing packs');
    await api.delete_pack('2026-05-20');
    await api.delete_pack('2026-05-21');
    await api.delete_pack('2026-05-22');
    check(Object.keys(await volumes()).length === 0, 'deleting all packs left orphaned radar files');
    check(Object.values(await metadata()).every(item => !item.pinned), 'deleting all packs left weather pins');
    const frame = document.createElement('iframe');
    frame.src = '/';
    await new Promise(resolve => { frame.onload = resolve; document.body.append(frame); });
    const other = await frame.contentWindow.eval(`(async () => {
      const api = await import('/hookecho_weather_audit.js'); await api.default(); return api;
    })()`);
    await Promise.all([save('2026-05-23', ['shared-volume', 'first']),
      other.save_pack('2026-05-24', JSON.stringify(['shared-volume', 'second']), '[]')]);
    check(Object.keys(await volumes()).sort().join() === 'first,second,shared-volume', 'concurrent contexts lost committed volumes');
    await api.delete_pack('2026-05-23');
    check(Object.keys(await volumes()).sort().join() === 'second,shared-volume', 'cross-context shared volume was deleted');
    await other.delete_pack('2026-05-24');
    check(Object.keys(await volumes()).length === 0, 'cross-context deletion retained orphan volumes');
    frame.remove();
    await save('2026-05-25', ['older']);
    await new Promise((resolve, reject) => {
      const open = indexedDB.open('hookecho-packs');
      open.onsuccess = () => {
        const db = open.result;
        const tx = db.transaction('packs', 'readwrite');
        const store = tx.objectStore('packs');
        const read = store.get('KTLX-2026-05-25');
        read.onsuccess = () => {
          const pack = JSON.parse(read.result);
          pack.bytes = 250 * 1024 * 1024;
          pack.saved_at = 9999999999; // A future/tied timestamp must not evict the new save first.
          store.put(JSON.stringify(pack), 'KTLX-2026-05-25');
        };
        tx.oncomplete = () => { db.close(); resolve(); };
        tx.onabort = () => { db.close(); reject(tx.error); };
      };
      open.onerror = () => reject(open.error);
    });
    await save('2026-05-26', ['newest']);
    check(Object.keys(await volumes()).join() === 'newest', 'budget eviction discarded the just-saved pack');
    await api.delete_pack('2026-05-26');

    await save('2026-05-27', ['damaged-volume'], ['shared']);
    await save('2026-05-28', ['healthy-volume']);
    const damage = async () => {
      const db = await new Promise((resolve, reject) => {
        const request = indexedDB.open('hookecho-packs');
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
      });
      try {
        await new Promise((resolve, reject) => {
          const tx = db.transaction('packs', 'readwrite');
          tx.objectStore('packs').put('{', 'KTLX-2026-05-27');
          tx.oncomplete = resolve;
          tx.onabort = () => reject(tx.error);
        });
      } finally { db.close(); }
    };
    await damage();
    check(await api.ready() === '[true]', 'damaged replay hid healthy replay');
    await save('2026-05-29', ['new-volume']);
    check(await api.ready() === '[true,true]', 'damaged replay blocked a new save');
    check((await records('hookecho-packs', 'packs'))['KTLX-2026-05-27'] === '{',
      'unrelated save overwrote the damaged manifest');
    check('damaged-volume' in await volumes() && (await metadata()).shared.pinned,
      'files for damaged replay were reclaimed prematurely');
    await save('2026-05-27', ['recovered-volume'], ['shared']);
    check(await api.ready() === '[true,true,true]', 'saved replay did not replace damaged manifest');
    for (const day of ['27', '28', '29']) await api.delete_pack(`2026-05-${day}`);
    check(Object.keys(await volumes()).length === 0 && !(await metadata()).shared.pinned,
      'recovery did not restore normal file cleanup');

    await api.seed_object('rewrite');
    await api.pin_object('rewrite', true);
    await api.seed_object('rewrite');
    check((await metadata()).rewrite.pinned, 'rewriting weather bytes cleared an offline pin');
    await api.pin_object('rewrite', false);

    IDBObjectStore.prototype.put = function (...args) {
      const result = originalPut.apply(this, args);
      if (this.name === 'data' && args[1] === 'object-abort') {
        const tx = this.transaction;
        result.addEventListener('success', () => tx.abort(), {once: true});
      }
      return result;
    };
    try { await api.seed_object('object-abort'); }
    finally { IDBObjectStore.prototype.put = originalPut; }
    check(!('object-abort' in await records('hookecho-objects', 'data')),
      'aborted object body was committed');
    check(!('object-abort' in await metadata()), 'aborted object write left metadata without bytes');
    check(await api.read_object('object-abort'), 'failed persistent write lost its memory fallback');

    await api.seed_object('touch-race');
    const objects = await new Promise((resolve, reject) => {
      const request = indexedDB.open('hookecho-objects');
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
    let pinCommitted;
    IDBObjectStore.prototype.get = function (...args) {
      const result = originalGet.apply(this, args);
      if (this.name === 'meta' && args[0] === 'touch-race' && this.transaction.mode === 'readonly') {
        result.addEventListener('success', () => {
          // Queue a pin before the cache read's access-time update can create its write transaction.
          pinCommitted = new Promise((resolve, reject) => {
            const tx = objects.transaction('meta', 'readwrite');
            const store = tx.objectStore('meta');
            const request = originalGet.call(store, 'touch-race');
            request.onsuccess = () => {
              const item = JSON.parse(request.result);
              item.pinned = true;
              store.put(JSON.stringify(item), 'touch-race');
            };
            tx.oncomplete = resolve;
            tx.onabort = () => reject(tx.error);
          });
        }, {once: true});
      }
      return result;
    };
    try {
      check(await api.read_object('touch-race'), 'concurrent pin made cached bytes unreadable');
      check(pinCommitted, 'pin/read interleaving was not exercised');
      await pinCommitted;
    } finally { IDBObjectStore.prototype.get = originalGet; objects.close(); }
    check((await metadata())['touch-race'].pinned, 'access-time update overwrote a concurrent offline pin');
    await api.pin_object('touch-race', false);
    return ['replacement/deletion preserve shared files and release unowned files, including legacy orphans',
      'aborted/cancelled save preserves old manifest/files and rolls back new pins',
      'manifest bookkeeping reads no existing weather blobs; readiness still verifies them',
      'concurrent browser contexts preserve committed and shared radar files',
      'budget eviction preserves the just-saved pack despite stale timestamps',
      'object rewrites preserve pins and late transaction aborts leave no orphan metadata',
      'access-time updates preserve concurrent offline pins',
      'a damaged replay preserves its files without hiding healthy replays or blocking saves'];
  });
  await page.evaluate(async () => {
    const api = await import('/hookecho_weather_audit.js');
    await api.save_pack('2026-05-30', '["retention-volume"]', '["rewrite"]');
    const callbacks = globalThis.idbCallbacks = [];
    const restore = [];
    for (const [prototype, names] of [
      [IDBRequest.prototype, ['onsuccess', 'onerror']],
      [IDBOpenDBRequest.prototype, ['onupgradeneeded']],
      [IDBTransaction.prototype, ['oncomplete', 'onabort']],
    ]) {
      for (const name of names) {
        const descriptor = Object.getOwnPropertyDescriptor(prototype, name);
        Object.defineProperty(prototype, name, {...descriptor, set(callback) {
          if (typeof callback === 'function') callbacks.push(new WeakRef(callback));
          descriptor.set.call(this, callback);
        }});
        restore.push(() => Object.defineProperty(prototype, name, descriptor));
      }
    }
    try {
      for (let i = 0; i < 200; i++) {
        if (await api.ready() !== '[true]') throw new Error('readiness soak lost its replay');
      }
    } finally {
      for (const restoreDescriptor of restore) restoreDescriptor();
    }
  });
  const cdp = await page.createCDPSession();
  await cdp.send('HeapProfiler.collectGarbage');
  await cdp.send('HeapProfiler.collectGarbage');
  const retention = await page.evaluate(() => ({
    total: idbCallbacks.length, retained: idbCallbacks.filter(ref => ref.deref()).length,
  }));
  assert(retention.total >= 200, 'IDB callback soak did not exercise actual requests');
  assert.equal(retention.retained, 0, 'terminal IDB callbacks stay alive after operations settle');
  checks.push('settled replay and weather-cache operations release their browser callbacks');
  assert.equal(checks.length, 9);
  console.log(JSON.stringify({checks, retention}, null, 2));
} finally {
  await browser?.close();
  await new Promise(resolve => server.close(resolve));
  if (!process.env.HOOKECHO_WEATHER_HARNESS) await fs.rm(scratch, {recursive: true, force: true});
}
