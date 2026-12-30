import puppeteer from 'puppeteer';
import assert from 'node:assert/strict';
import {createServer} from 'node:http';
import {readFile} from 'node:fs/promises';
import path from 'node:path';
import {clickTarget, installUiTargets, openRadarPalettes} from './fixtures/ui.mjs';

const root = path.resolve('web');
const analyst = process.argv.includes('--analyst');
assert(!(analyst && process.argv.includes('--lightweight')), 'Choose one viewer to test');
let failNavigation = false;
const types = {'.html': 'text/html', '.js': 'application/javascript', '.wasm': 'application/wasm', '.ttf': 'font/ttf', '.png': 'image/png', '.webp': 'image/webp', '.json': 'application/json', '.webmanifest': 'application/manifest+json'};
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
  // ready can stay pending forever if an asset is missing during precache.
  // The worker claims this page only after installing the entire shell.
  await online.waitForFunction(() => !!navigator.serviceWorker.controller, {timeout: 30000});
  const shellKeys = await online.evaluate(async () => {
    const name = (await caches.keys()).find(name => name.startsWith('shell-'));
    return (await (await caches.open(name)).keys()).map(request => new URL(request.url).pathname);
  });
  assert(shellKeys.some(path => /^\/dist\/hookecho-[a-f0-9]+\.js$/.test(path)), 'missing engine glue');
  assert(!shellKeys.some(path => path.startsWith('/voice/tinyasr-')), 'never precache speech recognition');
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
  await installUiTargets(offline);
  await offline.setOfflineMode(true);
  await offline.goto(base, {waitUntil: 'load'});
  await offline.waitForFunction(() => !document.getElementById('boot'), {timeout: 90000});
  assert(await offline.$('#hookecho'));
  assert.equal(await offline.evaluate(() => typeof globalThis.__decodeVolume), 'function');
  for (const [name, dimensions] of Object.entries({
    console: [784, 336], mark: [128, 128], live: [300, 102], archive: [300, 102],
  })) {
    const artwork = await offline.evaluate(async key => {
      const image = new Image();
      image.src = globalThis.__interfaceUrls[key];
      await image.decode();
      return [image.naturalWidth, image.naturalHeight];
    }, name);
    assert.deepEqual(artwork, dimensions, name + ' must decode offline');
  }
  // Analyst also exports the radar bridge, but boots directly into its canvas.
  // Check the expected build explicitly so missing release features fail the test.
  assert.equal(await offline.evaluate(() => !!globalThis.__setup), !analyst, 'setup availability');
  if (analyst) {
    await offline.waitForSelector('#hookecho', {visible: true});
    assert.equal(await offline.$('#he-setup'), null);
  } else {
    await offline.setViewport({width: 1320, height: 840});
    await offline.goto(base + '?setup', {waitUntil: 'domcontentloaded'});
    await offline.waitForSelector('#he-setup[open]');
    await offline.waitForFunction(() => {
      const preview = document.querySelector('.su-monitor img');
      return preview?.naturalWidth > 0 && preview.src.includes('focus-thumb');
    });
    await offline.select('#su-layout', 'station');
    await offline.waitForFunction(() => {
      const preview = document.querySelector('.su-monitor img');
      return preview?.naturalWidth > 0 && preview.src.includes('station-thumb');
    });
    await offline.click('.su-cancel');
    await offline.waitForFunction(()=>!document.querySelector('#he-setup'));
    await offline.waitForSelector('[aria-label="Choose theme"]', {visible: true});
    await offline.click('[aria-label="Choose theme"]');
    await offline.waitForSelector('.rr-theme-picker[open]');
    assert.equal(await offline.$$eval('.rr-samples img', async images => {
      await Promise.all(images.map(image => image.decode()));
      return new Set(images.map(image => image.currentSrc)).size;
    }), 12, 'every theme should have its own preview offline');
    await offline.click('[aria-label="Close themes"]');
    await offline.waitForSelector('.rr-bar [aria-haspopup]');
    await offline.click('.rr-bar [aria-haspopup]');
    await offline.waitForSelector('[data-target="Dock panels"]');
    await offline.click('[data-target="Dock panels"]');
    await offline.waitForSelector('.rd-layout .rd-map');
    await offline.waitForSelector('.rd-layout [data-control="Site"] button');
    await offline.waitForSelector('.rd-layout [data-control="Loop"] button');
    await offline.click('.rd-templates');
    await offline.waitForSelector('.rt-compact[open]');
    assert.equal((await offline.$$('.rt-maps [data-template] .rt-map')).length, 10);
    await offline.click('.rt-previews');
    await offline.waitForSelector('.rt-grid');
    assert.equal(await offline.$$eval('[data-template] img', async images => {
      await Promise.all(images.map(image => image.decode()));
      return images.length;
    }), 10);
    const previews = shellKeys.filter(path => path.startsWith('/dist/radar-preview-'));
    assert.equal(previews.length, 22, 'ten desktop layouts plus twelve theme thumbnails');
    assert(previews.every(path => path.includes('-thumb-')), 'keep full screenshots out of the offline install');
    await offline.click('[aria-label="Enlarge Open sky"]');
    await offline.waitForFunction(() => {
      const image = document.querySelector('.rt-preview[open] img');
      return image?.naturalWidth > 0 && image.currentSrc === document.querySelector('[data-template="focus"] img').currentSrc;
    });
    await offline.click('.rt-use');
    await offline.waitForSelector('[data-mode="use"][data-template-id="focus"]');
    // The catalog and stop definitions must be usable on first open without a network.
    await openRadarPalettes(offline);
    await clickTarget(offline, 'Search radar palettes');
    await offline.keyboard.type('x-ray', {delay: 60});
    await clickTarget(offline, 'Rain intensity palette: X-Ray');
    await offline.waitForFunction(() => JSON.parse(localStorage.getItem('hookecho-settings')).palettes?.REF === 'builtin:X-Ray');
    await clickTarget(offline, 'Close controls');
    await offline.waitForSelector('.rd-region[data-panel="Colors panel"]', {hidden:true});
    console.log('Offline WxTools search and selection passed');
    await offline.waitForSelector('.rd-layout .rd-map');
    await offline.waitForSelector('.rd-layout [data-control="Loop"] button');
    await offline.click('.rd-templates');
    await offline.waitForSelector('.rt-flex');
    await offline.click('.rt-flex');
    await offline.waitForSelector('[data-template-id="flex"][data-mode="edit"] .rd-map');
    await offline.waitForSelector('[data-add="Tilt"]');
    await offline.click('[aria-label="Collapse editor"]');
    await offline.click('.rd-finish');
    await offline.waitForSelector('[data-template-id="flex"][data-mode="use"] .rd-map');
    await offline.click('.rd-templates');
    await offline.waitForSelector('.rt-full-map');
    await offline.click('.rt-full-map');
    await offline.waitForSelector('.rd-layout', {hidden: true});
    await offline.goto(base + '?setup', {waitUntil: 'domcontentloaded'});
    await offline.waitForSelector('#he-setup[open]');
    await offline.waitForFunction(() => document.querySelector('.su-monitor img')?.naturalWidth > 0);
    await offline.select('#su-layout', 'station');
    await offline.waitForFunction(() => {
      const preview = document.querySelector('.su-monitor img');
      return preview?.naturalWidth > 0 && preview.src.includes('station-thumb');
    });
    await offline.click('.su-cancel');
    await offline.waitForFunction(()=>!document.querySelector('#he-setup'));
    await offline.waitForSelector('.rr-bar [aria-haspopup]');
    console.log('Offline FlexLayout and template gallery passed');
  }
  // The default build carries the 3D viewer in the shell, even when scan data is offline.
  const hasVolume = await offline.evaluate(() => typeof globalThis.__openStormVolume === 'function');
  assert.equal(hasVolume, !analyst, 'Storm volume availability');
  if (hasVolume) {
    await offline.setViewport({width: 1320, height: 840});
    await offline.evaluate(() => globalThis.__openStormVolume('KDMX', -93.72, 41.73));
    const frame = await (await offline.waitForSelector('#storm-volume iframe')).contentFrame();
    await frame.waitForSelector('body.live #back', {visible: true});
    const scene = await frame.waitForSelector('#volumeWorkspace [data-window="stage"] #scene', {visible: true});
    assert.equal(await frame.$eval('#station', el => el.textContent), 'KDMX');
    assert.equal(await scene.evaluate(el => el.dataset.basemap), 'obsidian');
    // Voice UI ships with the workstation even without the optional English pack.
    await frame.focus('.he-talk');
    await offline.keyboard.press('m');
    await frame.waitForSelector('.he-speech .he-actions .yes', {visible: true});
    assert.match(await frame.$eval('.he-speech', el => el.innerText), /Download English/);
    await offline.keyboard.press('Escape');
    await frame.waitForSelector('.he-speech', {hidden: true});
    assert.equal(await offline.$('.he-speech'), null);
    // Exercise the separately cached React/FlexLayout bundle before any scan has arrived.
    await frame.click('#editVolume');
    await frame.waitForSelector('.wf-edit .flexlayout__tab_button', {visible: true});
    await frame.select('#moveGroup', 'camera');
    await frame.select('#moveTo', 'left');
    await frame.waitForFunction(() => {
      const camera = document.querySelector('[data-window="camera"] .zoom');
      return camera && camera.getBoundingClientRect().right <= document.querySelector('#scene').getBoundingClientRect().left;
    });
    await frame.click('#volumeCancel');
    await frame.waitForSelector('#stage .zoom', {visible: true});
    assert(await scene.evaluate(el => el === document.querySelector('#scene')), 'Docking must preserve the canvas');
    await frame.click('#back');
    await offline.waitForSelector('#storm-volume', {hidden: true});
    console.log('Offline Storm volume workspace, docking and return to radar passed');
  }
  assert.deepEqual(errors, []);
  console.log('Cold offline boot passed with HTTP cache cleared, local server stopped, and Cache Storage retained');
} finally {
  await browser.close();
  if (server.listening) await new Promise(resolve => server.close(resolve));
}
