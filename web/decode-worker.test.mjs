import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import vm from 'node:vm';

const source = await fs.readFile(new URL('./decode-worker.js', import.meta.url), 'utf8');

test('document imports dispatch to the import export and transfer prepared bytes', async () => {
  const calls = [], replies = [];
  const context = vm.createContext({
    self: {postMessage: (...args) => replies.push(args)}, performance, WebAssembly, Uint8Array,
    wasm: {prepare_import_document(bytes) { calls.push([...bytes]); return new Uint8Array([7, 9]); },
      decode_archive2() { throw new Error('import went to radar decoder'); }},
  });
  vm.runInContext(`${source}\nready = Promise.resolve(wasm);`, context);
  await context.self.onmessage({data: {id: 12, op: 'import', bytes: new Uint8Array([1, 2, 3]).buffer}});
  assert.deepEqual(calls, [[1, 2, 3]]);
  assert.equal(replies[0][0].id, 12);
  assert.deepEqual([...new Uint8Array(replies[0][0].ok)], [7, 9]);
  assert.equal(replies[0][1][0], replies[0][0].ok);
});

test('invalid imported documents fail only their job and allow the next import', async () => {
  const replies = [];
  let bad = true;
  const context = vm.createContext({
    self: {postMessage: message => replies.push(message)}, performance, WebAssembly, Uint8Array,
    wasm: {prepare_import_document() {
      if (bad) { bad = false; throw new Error('GIS exceeds 500,000 vertices'); }
      return new Uint8Array([8]);
    }},
  });
  vm.runInContext(`${source}\nready = Promise.resolve(wasm);`, context);
  await context.self.onmessage({data: {id: 1, op: 'import', bytes: new ArrayBuffer(0)}});
  await context.self.onmessage({data: {id: 2, op: 'import', bytes: new ArrayBuffer(0)}});
  assert.equal(replies[0].err, 'GIS exceeds 500,000 vertices');
  assert.equal(replies[0].fatal, false);
  assert.deepEqual([...new Uint8Array(replies[1].ok)], [8]);
});

test('3D radar builds use the volume worker export and transfer the voxel bytes', async () => {
  const replies = [];
  const context = vm.createContext({
    self: {postMessage: (...args) => replies.push(args)}, performance, WebAssembly, Uint8Array,
    wasm: {build_volume3d(bytes) {
      assert.deepEqual([...bytes], [1, 2, 3]);
      return new Uint8Array([9, 12]);
    }, decode_archive2() { throw new Error('3D request went to the archive decoder'); }},
  });
  vm.runInContext(`${source}\nready = Promise.resolve(wasm);`, context);
  await context.self.onmessage({data: {id: 3, op: 'volume3d', bytes: new Uint8Array([1, 2, 3]).buffer}});
  assert.deepEqual([...new Uint8Array(replies[0][0].ok)], [9, 12]);
  assert.equal(replies[0][1][0], replies[0][0].ok);
});

test('point samples return only a scalar and do not call the full-grid export', async () => {
  const replies = [];
  const context = vm.createContext({
    self: {postMessage: message => replies.push(message)}, performance, WebAssembly, Uint8Array,
    wasm: {sample_model_point(bytes) {
      assert.deepEqual([...bytes], [3, 4]);
      return new Uint8Array(new Float64Array([1002.4]).buffer);
    }},
  });
  vm.runInContext(`${source}\nready = Promise.resolve(wasm);`, context);
  await context.self.onmessage({data: {id: 9, op: 'model-point', bytes: new Uint8Array([3, 4]).buffer}});
  assert.equal(replies[0].id, 9);
  assert.equal(new Float64Array(replies[0].ok)[0], 1002.4);
});

const scan = await fs.readFile(new URL('../crates/wxdata/tests/data/kdmx-one-sweep.bin', import.meta.url));
const records = [];
for (let at = 24; at < scan.length;) {
  const end = at + 4 + Math.abs(scan.readInt32BE(at));
  records.push(scan.subarray(at, end));
  at = end;
}

function recordHarness({deviceMemory = 8, fail = false, bootOptions = {}} = {}) {
  const replies = [], helpers = [], serial = [];
  const id = bytes => records.findIndex(part => part.equals(bytes));
  class Helper {
    constructor(url) {
      assert.equal(url, 'https://app.test/worker.js?v=rev');
      helpers.push(this);
    }
    postMessage(message, transfers) {
      if (!message.batch) {
        assert.equal(message.helper, true);
        return this.onmessage({data: {ready: true}});
      }
      assert.equal(message.op, 'inflate');
      if (fail) throw Error('unable to dispatch');
      const {batch} = structuredClone(message, {transfer: transfers});
      const inflated = batch.map(part => Uint8Array.of(id(new Uint8Array(part))).buffer);
      // The second helper finishes first.
      setTimeout(() => this.onmessage({data: {inflated}}), this === helpers[0] ? 10 : 0);
    }
    terminate() { this.closed = true; }
  }
  const context = vm.createContext({
    self: {postMessage: reply => replies.push(reply), location: {href: 'https://app.test/worker.js?v=rev'}},
    performance, WebAssembly, Worker: Helper, navigator: {hardwareConcurrency: 8, deviceMemory},
    setTimeout, clearTimeout, Uint8Array, DataView,
    wasm: {
      inflate_radar_record: bytes => Uint8Array.of(id(bytes)),
      finish_radar_records(prefix, bodies, live) {
        assert.deepEqual(Buffer.from(prefix), scan.subarray(0, live ? 24 + records[0].length : 24));
        return Uint8Array.from(bodies, part => new Uint8Array(part)[0]);
      },
      decode_archive2(bytes) { serial.push(Buffer.from(bytes)); return Uint8Array.of(255); },
    },
  });
  vm.runInContext(`${source}\nboot = async () => wasm;`, context);
  const started = context.self.onmessage({data: {module: {}, glue: 'app.js', ...bootOptions}});
  return {helpers, serial, run: async (input, op = 'decode') => {
    await started;
    const bytes = Uint8Array.from(input).buffer;
    await context.self.onmessage({data: {id: 1, bytes, op}});
    const reply = replies.pop();
    assert.equal(reply.err, undefined);
    return [...new Uint8Array(reply.ok)];
  }, close() { vm.runInContext('clearTimeout(releaseTimer); releaseHelpers();', context); }};
}

test('default decoder preserves signed LDM boundaries and live chunk order, reusing helpers', async t => {
  const h = recordHarness();
  t.after(h.close);
  assert.deepEqual(await h.run(scan), [0, 1, 2, 3, 4, 5, 6]);
  const chunks = [scan.subarray(0, 24 + records[0].length), ...records.slice(1)];
  const framed = Buffer.concat(chunks.flatMap(part => {
    const size = Buffer.alloc(4);
    size.writeUInt32LE(part.length);
    return [size, part];
  }));
  assert.deepEqual(await h.run(framed, 'assemble'), [1, 2, 3, 4, 5, 6]);
  assert.equal(h.helpers.length, 2);
  assert.equal(h.serial.length, 0);
});

test('an explicit opt-out and helper workers never start additional workers', async t => {
  for (const bootOptions of [{parallelRadar: false}, {helper: true}]) {
    const h = recordHarness({bootOptions});
    t.after(h.close);
    assert.deepEqual(await h.run(scan), [255]);
    assert.equal(h.helpers.length, 0);
  }
});

test('partial uploads, low-memory devices and worker failures keep the original decoder input', async t => {
  for (const [options, bytes] of [[{}, scan.subarray(0, -1)], [{deviceMemory: 2}, scan], [{fail: true}, scan]]) {
    const h = recordHarness(options);
    t.after(h.close);
    assert.deepEqual(await h.run(bytes), [255]);
    assert.deepEqual(h.serial, [bytes]);
    assert.equal(h.helpers.length, options.fail ? 2 : 0);
    assert(h.helpers.every(worker => worker.closed));
  }
});
