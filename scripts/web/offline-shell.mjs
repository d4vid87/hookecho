import puppeteer from 'puppeteer';
import assert from 'node:assert/strict';
import {createServer} from 'node:http';
import {readFile} from 'node:fs/promises';
import path from 'node:path';

const root = path.resolve('web');
let failNavigation = false;
const types = {'.html': 'text/html', '.js': 'application/javascript', '.wasm': 'application/wasm', '.ttf': 'font/ttf', '.png': 'image/png', '.json': 'application/json', '.webmanifest': 'application/manifest+json'};
const server = createServer(async (request, response) => {
  const pathname = new URL(request.url, 'http://local.test').pathname;
  if (pathname === '/test/1/2/3.pbf') {
    response.writeHead(200, {'content-type': 'application/x-protobuf', vary: 'Accept'})
      .end(request.headers['x-hookecho-cache-bytes'] ? 'leaked' : 'tile');
    return;
  }
  if (failNavigation && pathname === '/') {
    response.writeHead(503, {'content-type': 'text/html'}).end('<html>temporary outage</html>');
    return;
  }
  const file = path.resolve(root, '.' + (pathname === '/' ? '/index.html' : pathname));
  if (!file.startsWith(root + path.sep)) { response.writeHead(403).end(); return; }
  try {
    const headers = {'content-type': types[path.extname(file)] ?? 'application/octet-stream', 'cache-control': 'no-cache'};
    // Exercise Cache Storage with negotiated encodings and the original URL.
    if (/\.(wasm|ttf)$/.test(file) && request.headers['accept-encoding']?.split(',').some(v => v.trim() === 'br')) {
      const encoded = await readFile(file + '.br');
      response.writeHead(200, {...headers, 'content-encoding': 'br', vary: 'Accept-Encoding'}).end(encoded);
      return;
    }
    const bytes = await readFile(file);
    response.writeHead(200, headers).end(bytes);
  } catch { response.writeHead(404).end(); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const base = `http://127.0.0.1:${server.address().port}/`;
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_BIN ?? puppeteer.executablePath(), headless: true,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'],
});
const errors = [];
async function open() {
  const page = await browser.newPage();
  page.on('pageerror', error => errors.push(error.message));
  await page.evaluateOnNewDocument(() => {
    Object.defineProperty(navigator, 'gpu', {value: undefined});
    if (!localStorage.getItem('hookecho-settings')) localStorage.setItem('hookecho-settings', JSON.stringify({
      setup_done: true, seeded_workspaces: true, default_site: 'KDMX', radar_feed: 'ArchiveOnly',
    }));
  });
  return page;
}
try {
  const online = await open();
  await online.goto(base, {waitUntil: 'load'});
  await online.waitForFunction(() => !document.getElementById('boot'), {timeout: 90000});
  const engines = await online.evaluate(() => performance.getEntriesByType('resource')
    .filter(entry => entry.name.endsWith('.wasm')).map(entry => [entry.encodedBodySize, entry.decodedBodySize]));
  assert.equal(engines.length, 1, 'only download the engine once');
  assert(engines[0][0] > 0 && engines[0][0] < engines[0][1], 'browser should receive a compressed engine');
  await online.evaluate(() => navigator.serviceWorker.ready);
  await online.waitForFunction(() => !!navigator.serviceWorker.controller);
  const shellKeys = await online.evaluate(async () => {
    const name = (await caches.keys()).find(name => name.startsWith('shell-'));
    return (await (await caches.open(name)).keys()).map(request => new URL(request.url).pathname);
  });
  assert(shellKeys.some(path => /^\/dist\/hookecho-[a-f0-9]+\.js$/.test(path)), 'missing engine glue');
  assert(!shellKeys.some(path => path.includes('/snippets/')), 'engine must include all inline modules');
  assert(!shellKeys.some(path => path.endsWith('.br')), 'alternate encodings must not add offline cache entries');
  // A real Cache Storage round trip checks that the key carries the size on
  // restart, and cache lookup with the original request still honors Vary.
  assert.equal(await online.evaluate(async () =>
    (await fetch('/test/1/2/3.pbf', {headers: {Accept: 'application/x-protobuf'}})).text()), 'tile');
  await online.waitForFunction(async () => {
    const cache = await caches.open('tiles-v3');
    const path = '/test/1/2/3.pbf';
    const [key] = await cache.keys(new Request(path, {headers: {Accept: 'application/x-protobuf'}}));
    return key?.headers.get('x-hookecho-cache-bytes') === '4' &&
      await (await cache.match(key)).text() === 'tile' && !await cache.match(path);
  }, {timeout: 5000});
  failNavigation = true;
  await online.reload({waitUntil: 'load'});
  await online.waitForFunction(() => !document.getElementById('boot'), {timeout: 90000});
  assert(await online.$('#hookecho'), 'HTTP 503 must use the installed app');
  console.log('HTTP 503 preserves and boots the installed shell');
  const session = await online.createCDPSession();
  await session.send('Network.clearBrowserCache');
  await online.close();
  await new Promise(resolve => server.close(resolve));
  const offline = await open();
  await offline.setOfflineMode(true);
  await offline.goto(base, {waitUntil: 'load'});
  await offline.waitForFunction(() => !document.getElementById('boot'), {timeout: 90000});
  assert(await offline.$('#hookecho'));
  assert.equal(await offline.evaluate(() => typeof globalThis.__decodeVolume), 'function');
  for (const [name, dimensions] of Object.entries({
    console: [784, 336], wordmark: [480, 180], live: [300, 102], archive: [300, 102],
  })) {
    const artwork = await offline.evaluate(async key => {
      const image = new Image();
      image.src = globalThis.__interfaceUrls[key];
      await image.decode();
      return [image.naturalWidth, image.naturalHeight];
    }, name);
    assert.deepEqual(artwork, dimensions, name + ' must decode offline');
  }
  assert.deepEqual(errors, []);
  console.log('Cold offline boot passed with HTTP cache cleared, local server stopped, and Cache Storage retained');
} finally {
  await browser.close();
  if (server.listening) await new Promise(resolve => server.close(resolve));
}
