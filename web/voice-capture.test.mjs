import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';

function capture(sampleRate) {
  const messages = [];
  let processor;
  runInNewContext(readFileSync(new URL('../scripts/web/voice/capture.js', import.meta.url), 'utf8'), {
    sampleRate,
    AudioWorkletProcessor: class {
      port = { postMessage(data) { messages.push(structuredClone(data)); } };
    },
    registerProcessor(name, Processor) {
      assert.equal(name, 'hookecho-ptt');
      processor = new Processor();
    },
  });
  const flush = () => processor.port.onmessage({ data: 'flush' });
  const push = (n) => processor.process([[new Float32Array(n).fill(0.25)]]);
  return { messages, flush, push };
}

for (const rate of [16000, 44100, 48000]) {
  test('PTT drains final samples in order once at ' + rate, () => {
    const { messages, flush, push } = capture(rate);
    const size = rate / 10;
    for (let i = 0; i < size; i += 128) push(Math.min(128, size - i));
    flush();
    flush();
    assert.equal(push(128), false);
    assert.deepEqual(messages.map(m => m?.length), [640, 640, 320, undefined]);
    assert.equal(messages.at(-1), null);
    assert.ok(messages.slice(0, -1).every(m => m.every(v => v === 0.25)));
  });
}

test('PTT caps output and new sessions inherit no tail', () => {
  const { messages, flush, push } = capture(48000);
  assert.equal(push(48000 * 6), false);
  flush();
  assert.equal(messages.length, 125);
  assert.equal(messages.reduce((n, m) => n + m.length, 0), 80000);
  const next = capture(48000);
  next.flush();
  assert.deepEqual(next.messages, [null]);
});

test('releasing one sample before a full second preserves all 639 pending samples', () => {
  const { messages, flush, push } = capture(16000);
  push(15999);
  flush();
  assert.equal(messages.at(-2).length, 639);
  assert.equal(messages.at(-1), null);
  assert.equal(messages.slice(0, -1).reduce((n, m) => n + m.length, 0), 15999);
});
