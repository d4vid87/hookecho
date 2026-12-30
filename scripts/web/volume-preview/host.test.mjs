import test from 'node:test';
import assert from 'node:assert/strict';
import { openVolume } from './host.mjs';

function installFrame(t) {
  let frame;
  globalThis.document = {
    querySelector: () => null,
    getElementById: () => null,
    createElement: () => ({
      style: {},
      setAttribute() {},
      focus() {},
      remove() {},
      append(child) {
        frame = child;
      },
      showModal() {
        this.open = true;
      },
      close() {
        this.open = false;
        this.onclose();
      },
    }),
    body: { append() {} },
  };
  t.after(() => {
    delete globalThis.document;
    delete globalThis.__decodeVolume;
  });
  return () => frame;
}

test('opening and closing the volume reset voice on the window losing control', (t) => {
  const frame = installFrame(t);
  const radar = new EventTarget();
  globalThis.dispatchEvent = radar.dispatchEvent.bind(radar);
  t.after(() => { delete globalThis.dispatchEvent; });
  const resets = [];
  radar.addEventListener('hookecho-voice-reset', () => resets.push('map'));
  openVolume(() => {}, 'KFWS', -97, 33);
  assert.deepEqual(resets, ['map']);
  const view = frame();
  view.contentWindow = new EventTarget();
  view.contentWindow.addEventListener('hookecho-voice-reset', () => resets.push('volume'));
  view.liveVolume.close();
  assert.deepEqual(resets, ['map', 'volume']);
});

test('only an open volume receives radar theme changes', (t) => {
  const frame = installFrame(t);
  const radar = new EventTarget();
  globalThis.addEventListener = radar.addEventListener.bind(radar);
  globalThis.removeEventListener = radar.removeEventListener.bind(radar);
  t.after(() => {
    delete globalThis.addEventListener;
    delete globalThis.removeEventListener;
  });
  openVolume(() => {}, 'KFWS', -97, 33);
  const view = frame();
  view.contentWindow = new EventTarget();
  let updates = 0;
  view.contentWindow.addEventListener('hookecho-theme', () => updates++);
  radar.dispatchEvent(new Event('hookecho-theme'));
  assert.equal(updates, 1);
  view.liveVolume.close();
  radar.dispatchEvent(new Event('hookecho-theme'));
  assert.equal(updates, 1);
});

test('products reuse only a matching pinned scan, and refresh still checks the catalog', async (t) => {
  const frame = installFrame(t);
  let downloads = 0,
    decodes = 0;
  const archive = 'KRTX20261220_024904_V06';
  globalThis.__decodeVolume = async (bytes) => {
    decodes++;
    return Uint8Array.of(bytes.at(-1));
  };
  openVolume(
    async (site, lon, lat, previous, object) => {
      downloads++;
      const name = new TextEncoder().encode(object || archive);
      return Uint8Array.of(...name, name.length, 0);
    },
    'KRTX',
    -123,
    45,
  );
  const host = frame().liveVolume;
  const target = { station: 'KRTX', lon: -123, lat: 45, archive };
  const initial = await host.read('');
  assert.equal((await host.read('', 'vel', target))[0], 1);
  assert.equal((await host.read('', 'cc', target))[0], 2);
  assert.equal(await host.read('', 'ref', target), initial);
  assert.deepEqual([downloads, decodes], [1, 3]);
  await host.read('', 'ref', { ...target, lon: -122 });
  await host.read('', 'ref', { ...target, lon: -122, archive: 'KRTX20261220_025615_V06' });
  await host.read(archive);
  assert.deepEqual([downloads, decodes], [4, 6]);
  host.close();
});

test('closing a volume drops late downloads and cancels pending decoding', async (t) => {
  const getFrame = installFrame(t);
  let finishDownload, finishDecode;
  let cancelled = 0,
    decoded = 0;
  globalThis.__decodeVolume = () => {
    decoded++;
    const job = new Promise((resolve) => {
      finishDecode = resolve;
    });
    job.cancel = () => {
      cancelled++;
    };
    return job;
  };
  openVolume(
    () =>
      new Promise((resolve) => {
        finishDownload = resolve;
      }),
    'KRTX',
    -123,
    45,
  );
  let frame = getFrame();
  const pending = frame.liveVolume.read('');
  frame.liveVolume.close();
  finishDownload(new Uint8Array(1));
  assert.equal(await pending, null);
  assert.equal(await frame.liveVolume.read(''), null);
  assert.equal(decoded, 0);

  openVolume(async () => new Uint8Array(1), 'KRTX', -123, 45);
  frame = getFrame();
  const decoding = frame.liveVolume.read('');
  await Promise.resolve();
  frame.liveVolume.close();
  finishDecode('late packet');
  assert.equal(await decoding, null);
  assert.equal(decoded, 1);
  assert.equal(cancelled, 1);
});

test('cell metrics use separate coordinates and preserve cached product bytes', async (t) => {
  const frame = installFrame(t);
  const object = 'KFWS20191021_021306_V06';
  const name = new TextEncoder().encode(object);
  let calls = 0;
  const bytes = Uint8Array.of(...new Uint8Array(16), ...name, name.length, 0);
  globalThis.__decodeVolume = async (packet) => {
    if (packet.at(-1) === 6) {
      const point = new DataView(packet.buffer, packet.byteOffset);
      assert.equal(point.getFloat64(0, true), -96.7);
      assert.equal(point.getFloat64(8, true), 32.95);
      return new TextEncoder().encode('[null,0.975]');
    }
    return Uint8Array.of(packet.at(-1));
  };
  openVolume(
    async () => {
      calls++;
      return bytes;
    },
    'KFWS',
    -96.75,
    32.91,
    false,
    object,
  );
  const host = frame().liveVolume;
  assert.equal((await host.read('', 'zdr'))[0], 4);
  assert.deepEqual(await host.metrics('KFWS', -96.7, 32.95, object), [null, 0.975]);
  assert.equal((await host.read('', 'kdp'))[0], 5);
  assert.equal(calls, 1);
  assert.deepEqual(bytes.slice(0, 16), new Uint8Array(16));
  host.close();
});

test('split size follows the device and orientation and cancelled drags roll back', (t) => {
  const frame = installFrame(t);
  const make = document.createElement;
  const offsets = new Map();
  document.body.style = {
    setProperty: (key, value) => offsets.set(key, value),
    removeProperty: key => offsets.delete(key),
  };
  let modal, divider, resize, coarse = false;
  const settings = new Map();
  globalThis.localStorage = {
    getItem: key => settings.get(key),
    setItem: (key, value) => settings.set(key, value),
  };
  globalThis.window = {
    matchMedia: () => ({ matches: coarse }),
    addEventListener: (_, listener) => { resize = listener; },
    removeEventListener: () => { resize = null; },
  };
  globalThis.innerWidth = 1200;
  globalThis.innerHeight = 900;
  t.after(() => {
    for (const key of ['window', 'localStorage', 'innerWidth', 'innerHeight']) delete globalThis[key];
  });
  document.createElement = tag => {
    const el = make();
    if (tag === 'dialog') {
      modal = el;
      el.show = el.showModal;
      Object.defineProperty(el, 'offsetWidth', { get: () => Math.round(parseFloat(el.style.width)) });
    }
    if (tag === 'div') {
      divider = el;
      el.setPointerCapture = () => {};
    }
    return el;
  };
  openVolume(() => {}, 'KFWS', -97, 33);
  const host = frame().liveVolume;
  host.setSplit(true);
  assert.equal(modal.offsetWidth, 588);
  assert.equal(offsets.get('--volume-width'), '588px');
  divider.onkeydown({ key: 'ArrowLeft', preventDefault() {} });
  assert.equal(modal.offsetWidth, 620);
  assert.equal(offsets.get('--volume-width'), '620px');
  const event = { pointerId: 2, button: 0, clientX: 200 };
  divider.onpointerdown(event);
  divider.onpointermove(event);
  assert.equal(modal.offsetWidth, 940);
  divider.onpointercancel(event);
  assert.equal(modal.offsetWidth, 620);
  host.setSplit(false);
  assert.equal(offsets.size, 0);
  coarse = true;
  host.setSplit(true);
  assert.equal(modal.offsetWidth, 588);
  divider.onpointerdown(event);
  divider.onpointermove(event);
  divider.onpointerup(event);
  globalThis.innerHeight = 1300;
  resize();
  assert.equal(modal.offsetWidth, 588);
  globalThis.innerHeight = 900;
  resize();
  assert.equal(modal.offsetWidth, 940);
  host.close();
  assert.equal(resize, null);
  assert.equal(offsets.size, 0);
  coarse = false;
  openVolume(() => {}, 'KFWS', -97, 33);
  frame().liveVolume.setSplit(true);
  assert.equal(modal.offsetWidth, 620);
  frame().liveVolume.close();
});
