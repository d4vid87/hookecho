import test from 'node:test';
import assert from 'node:assert/strict';
import { openVolume } from './host.mjs';

test('closing a volume drops late downloads and cancels pending decoding', async (t) => {
  let frame;
  globalThis.document = {
    querySelector: () => null,
    getElementById: () => null,
    createElement: () => ({
      style: {}, setAttribute() {}, focus() {}, remove() {},
      append(child) { frame = child; },
      showModal() { this.open = true; },
      close() { this.open = false; this.onclose(); },
    }),
    body: { append() {} },
  };
  t.after(() => {
    delete globalThis.document;
    delete globalThis.__decodeVolume;
  });
  let finishDownload, finishDecode;
  let cancelled = 0, decoded = 0;
  globalThis.__decodeVolume = () => {
    decoded++;
    const job = new Promise(resolve => { finishDecode = resolve; });
    job.cancel = () => { cancelled++; };
    return job;
  };
  openVolume(() => new Promise(resolve => { finishDownload = resolve; }), 'KRTX', -123, 45);
  const pending = frame.liveVolume.read('');
  frame.liveVolume.close();
  finishDownload(new Uint8Array(1));
  assert.equal(await pending, null);
  assert.equal(await frame.liveVolume.read(''), null);
  assert.equal(decoded, 0);

  openVolume(async () => new Uint8Array(1), 'KRTX', -123, 45);
  const decoding = frame.liveVolume.read('');
  await Promise.resolve();
  frame.liveVolume.close();
  finishDecode('late packet');
  assert.equal(await decoding, null);
  assert.equal(decoded, 1);
  assert.equal(cancelled, 1);
});
