import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import vm from 'node:vm';

const page = await readFile(new URL('./index.src.html', import.meta.url), 'utf8');
const early = [...page.matchAll(/<script>([\s\S]*?)<\/script>/g)]
  .find(([, source]) => source.includes('WebAssembly.compile'))[1].replaceAll('import(', 'load(');
const script = [...page.matchAll(/<script type="module">([\s\S]*?)<\/script>/g)]
  .find(([, source]) => source.includes('await engineStartup'))[1]
  .replaceAll('import.meta.url', 'location.href').replaceAll('import(', 'load(');

function boot({gpu, scripts, helpers, compileStreaming, response = () => new Response('wasm'), familyHub = false} = {}) {
  const events = [], workerMessages = [];
  const overlay = {remove: () => events.push('ready'), appendChild() {}, addEventListener() {}};
  const context = {
    performance, navigator: {gpu}, URL, setTimeout, clearTimeout, AbortController, familyHub, addEventListener() {},
    window: new EventTarget(), Event,
    Worker: class { postMessage(message) { workerMessages.push(message); } },
    document: {getElementById: () => overlay, createElement: () => ({})},
    location: new URL('https://app.test/'), console: {warn() {}, error() {}},
    async fetch(url, {signal}) { events.push('fetch'); return response(signal); },
    WebAssembly: {compileStreaming, compile: () => 'buffered'},
    async load(url) {
      events.push(url);
      await scripts;
      return {
        feedFetch: fetch => { events.push('feed'); return fetch; },
        makeBridge: ({spawnWorker}) => { events.push('bridge'); spawnWorker(); },
        default: ({module_or_path}) => events.push(module_or_path),
        start: id => events.push(id),
      };
    },
  };
  vm.runInNewContext(early, context);
  const done = Promise.resolve(helpers).then(() => vm.runInContext(`(async () => { ${script} })()`, context));
  return {events, done, overlay, workerMessages, context};
}

test('offline installation waits for paint and registers once even if startup stalls', async () => {
  const installer = [...page.matchAll(/<script>([\s\S]*?)<\/script>/g)]
    .find(([, source]) => source.includes('navigator.serviceWorker.register'))[1];
  for (const stalled of [false, true]) {
    const {context, done} = boot();
    const frames = [], registrations = [];
    let deadline;
    vm.runInNewContext(installer, {
      navigator: {serviceWorker: {async register(url) { registrations.push(url); }}},
      addEventListener: context.window.addEventListener.bind(context.window),
      requestAnimationFrame: fn => frames.push(fn),
      setTimeout(fn, ms) { assert.equal(ms, 5000); deadline = fn; return 1; },
      clearTimeout() {},
    });
    assert.deepEqual(registrations, []);
    if (stalled) deadline();
    await done;
    frames.shift()();
    assert.equal(registrations.length, Number(stalled));
    frames.shift()();
    deadline();
    assert.deepEqual(registrations, ['/sw.js']);
  }
});

test('regular startup enables adaptive decoding and Family Hub opts out', async () => {
  for (const familyHub of [false, true]) {
    const {done, workerMessages} = boot({familyHub});
    await done;
    assert.equal(workerMessages.length, 1);
    assert.equal(workerMessages[0].parallelRadar, !familyHub);
  }
});

test('engine compilation overlaps all three script loads and waits for scripts before starting', async () => {
  let release;
  const scripts = new Promise(resolve => { release = resolve; });
  let compiling = false;
  const {events, done} = boot({scripts, compileStreaming: () => { compiling = true; return 'streamed'; }});
  await new Promise(resolve => setImmediate(resolve));
  const pending = [...events];
  const overlapped = compiling;
  release();
  await done;
  assert.deepEqual(pending.sort(), ['./decode-bridge.js', './dist/hookecho.js?boot=2', './feed-fetch.js', 'fetch']);
  assert.equal(overlapped, true);
  assert.deepEqual(events.slice(-5), ['feed', 'bridge', 'streamed', 'hookecho', 'ready']);
});

test('critical downloads and compile proceed in the head before UI helpers finish', async () => {
  assert.ok(page.indexOf('const engineStartup') < page.indexOf('</head>'));
  let release;
  const helpers = new Promise(resolve => { release = resolve; });
  const {events, done} = boot({helpers, compileStreaming: () => { events.push('compiling'); return 'streamed'; }});
  await new Promise(resolve => setImmediate(resolve));
  const pending = [...events];
  release();
  await done;
  assert.deepEqual(pending, ['fetch', './feed-fetch.js', './dist/hookecho.js?boot=2', './decode-bridge.js', 'compiling']);
  assert.equal(events.at(-1), 'ready');
});

test('buffered compilation works when streaming is missing or rejects', async () => {
  for (const [compileStreaming, fetches] of [
    [undefined, 1],
    [async () => { throw new Error('unsupported'); }, 1],
    [async response => { await response.arrayBuffer(); throw new Error('consumed'); }, 2],
  ]) {
    const {events, done} = boot({compileStreaming});
    await done;
    assert.equal(events.filter(item => item === 'fetch').length, fetches);
    assert.deepEqual(events.slice(-3), ['buffered', 'hookecho', 'ready']);
  }
});

test('a failed engine download keeps the startup error visible', async () => {
  const {events, done, overlay} = boot({response: () => new Response(null, {status: 503})});
  await done;
  assert.match(overlay.textContent, /loading radar engine.*HTTP 503/);
  assert.ok(!events.includes('ready'));
});

test('a failed script cancels the engine download and retains the script error', async () => {
  let download;
  const {done, overlay} = boot({
    scripts: Promise.reject(new Error('script unavailable')),
    response: signal => new Promise((_, reject) => {
      download = signal;
      signal.addEventListener('abort', () => reject(signal.reason));
    }),
  });
  await done;
  assert.equal(download.aborted, true);
  assert.match(overlay.textContent, /loading scripts.*script unavailable/);
});

test('software adapters prefer WebGL without blocking startup on unavailable device info', async () => {
  for (const [requestAdapter, expected] of [
    [async () => ({info: {isFallbackAdapter: true}}), true],
    [async () => ({info: {architecture: 'swiftshader'}}), true],
    [() => new Promise(resolve => setTimeout(() => resolve({info: {architecture: 'swiftshader'}}), 30)), true],
    [async () => ({info: {description: 'hardware'}}), false],
    [async () => { throw Error('denied'); }, false],
    [() => new Promise(() => {}), false],
  ]) {
    const {done, context, events} = boot({gpu: {requestAdapter}});
    await done;
    assert.equal(context.hookechoSoftwareGpu, expected);
    assert.equal(events.at(-1), 'ready');
  }
});
