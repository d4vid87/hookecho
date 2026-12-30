// Run against the built viewer. GPS and the route provider are local fixtures by
// default. HOOKECHO_TEST_OSRM opts into a real request between two public city centers.
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import {fixtureRadar} from './fixtures/radar.mjs';
import {installUiTargets, clickTarget, targetPoint} from './fixtures/ui.mjs';

const base = new URL(process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:4357/');
const endpoint = new URL(process.env.HOOKECHO_TEST_OSRM || 'https://routing.test').origin;
const browser = await puppeteer.launch({headless: true, executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader']});
try {
  const page = await browser.newPage();
  const errors = [], requests = [];
  page.on('pageerror', err => errors.push(err.message));
  await page.setViewport({width: 1380, height: 1040});
  await page.setBypassServiceWorker(true);
  await installUiTargets(page);
  await page.evaluateOnNewDocument(endpoint => {
    localStorage.setItem('hookecho-settings', JSON.stringify({setup_done: true, seeded_workspaces: true,
      default_site: 'KTLX', mute_alerts: true, route_endpoint: endpoint, toolbar: {pins: ['Field']}}));
    Object.defineProperty(navigator, 'gpu', {value: undefined});
    const watches = new Map();
    window.sendFix = (longitude, latitude, age = 0) => {
      for (const [ok] of watches.values()) ok({coords: {longitude, latitude}, timestamp: Date.now() - age});
    };
    window.gpsCount = () => watches.size;
    let next = 0;
    Object.defineProperty(navigator, 'geolocation', {value: {
      watchPosition(ok, err) {
        const id = ++next;
        watches.set(id, [ok, err]);
        if (id === 1) queueMicrotask(() => err({code: 1, message: 'Permission denied'}));
        return id;
      },
      clearWatch(id) { watches.delete(id); },
    }});
    window.exports = [];
    HTMLAnchorElement.prototype.click = async function () {
      if (this.download) window.exports.push(JSON.parse(await (await fetch(this.href)).text()));
    };
  }, endpoint);
  await page.setRequestInterception(true);
  page.on('request', r => {
    const url = new URL(r.url());
    if (url.origin === endpoint) {
      requests.push(url.pathname);
      if (process.env.HOOKECHO_TEST_OSRM) return r.continue();
      return r.respond({status: 200, headers: {'access-control-allow-origin': '*'}, contentType: 'application/json',
        body: JSON.stringify({code: 'Ok', routes: [{distance: 32000, duration: 1800,
          geometry: {coordinates: [[-97.5164,35.4676],[-97.45,35.35],[-97.4395,35.2226]]}}]})});
    }
    if (url.pathname === '/geo.json') return r.respond({status: 200, body: 'null'});
    if (/^https?:$/.test(url.protocol) && (url.origin !== base.origin || url.pathname.startsWith('/proxy/'))) return r.abort();
    return r.continue();
  });
  await page.goto(base.origin + '/#goto=KTLX,-97.65,35.55,7.6', {waitUntil: 'domcontentloaded'});
  const click = async name => {
    // Switching tabs or GPS status can re-anchor the panel. Wait for two
    // subsequent paints with the same hit rectangle before clicking.
    await targetPoint(page, name);
    await page.waitForFunction(name => {
      const {pass, controls} = window.__hookechoUiTargets;
      const rect = JSON.stringify(controls[name]);
      const previous = window.lastTarget;
      if (previous?.pass === pass) return false;
      const matches = previous?.name === name && previous.rect === rect ? previous.matches + 1 : 0;
      window.lastTarget = {pass, name, rect, matches};
      return !!rect && matches >= 2;
    }, {timeout: 10000}, name);
    await clickTarget(page, name);
  };
  const wait = n => page.waitForFunction(n => window.gpsCount() === n, {}, n);
  const fix = async (...args) => {
    await page.evaluate(args => window.sendFix(...args), args);
    // Let egui resize the panel once the GPS status line changes.
    await new Promise(resolve => setTimeout(resolve, 700));
  };
  const exported = async index => {
    await page.waitForFunction(i => window.exports.length > i, {timeout: 15000}, index);
    return page.evaluate(i => window.exports[i].features, index);
  };
  await click('Toggle Field mode');
  await targetPoint(page, 'Field Target');
  await wait(0);
  await click('Use field GPS');
  await wait(0);
  await click('Use field GPS');
  await wait(1);
  await fix(-97.5164, 35.4676, 60000); // Recent cached fix predating page navigation.
  await click('Arrange Compass tools');
  await click('Compass dock Right');
  await click('Move Watch up');
  await click('Save placement');
  assert.equal(await page.evaluate(() => window.gpsCount()), 1);
  assert((await targetPoint(page, 'Field Target')).x > 690);
  await click('Field Route');
  await click('Add reference');
  await fix(-97.4395, 35.2226);
  await click('Add reference');
  await click('Road routing and export');
  assert.equal(requests.length, 0);
  const [response] = await Promise.all([
    page.waitForResponse(r => r.url().startsWith(endpoint + '/'), {timeout: 15000}),
    click('Calculate road route'),
  ]);
  assert(response.ok());
  assert.deepEqual(requests, ['/route/v1/driving/-97.516400,35.467600;-97.439500,35.222600']);
  await click('Export field routes');
  const [route] = await exported(0);
  assert.equal(route.geometry.type, 'LineString');
  assert(route.properties.distance_m > 25000 && route.properties.distance_m < 50000);
  console.log('Explicit routing and GeoJSON passed', route.properties);
  await click('Field Log');
  await fix(-100, 35, 180000);
  await click('Log Rain');
  await click('Log Hail');
  await click('Undo observation');
  await click('Export observations');
  const notes = await exported(1);
  assert.equal(notes.length, 1);
  assert.equal(notes[0].properties.observation, 'Rain');
  assert.deepEqual(notes[0].geometry.coordinates, [-97.4395,35.2226]);
  assert(Number.isFinite(Date.parse(notes[0].properties.recorded_utc)));
  await click('Field Target');
  await click('Disconnect field GPS');
  await wait(0);
  await click('Use field GPS');
  await wait(1);
  await click('Disconnect field GPS');
  await wait(0);
  assert.deepEqual(errors, []);
  console.log('Compass, denial, reconnect, stale fix rejection, observation undo/export and immediate disconnect passed');
  await page.close();
  await checkSnapshot(browser, base);
} finally {
  await browser.close();
}

// Save a scan late in the day, reopen from a live Level III pane without a
// network, and check that only the six saved frames are used after reconnect.
async function checkSnapshot(browser, base) {
  const context = await browser.createBrowserContext();
  const networkState = {};
  const open = async hash => {
    const page = await context.newPage();
    await page.setViewport({width: 1380, height: 1040});
    await installUiTargets(page);
    await page.setBypassServiceWorker(true);
    const counts = await fixtureRadar(page, {loopFrames: true, frameCount: 12,
      appOrigin: base.origin, emptyOverlays: true, networkState});
    await page.evaluateOnNewDocument(() => {
      Object.defineProperty(navigator, 'gpu', {value: undefined});
      localStorage.setItem('hookecho-settings', JSON.stringify({setup_done: true, seeded_workspaces: true,
        default_site: 'KDMX', radar_data_level: 'LevelIII', mute_alerts: true, toolbar: {pins: ['Field']}}));
    });
    await page.goto(base.origin + '/' + hash, {waitUntil: 'domcontentloaded'});
    await targetPoint(page, 'Toggle Field mode');
    await clickTarget(page, 'Toggle Field mode');
    await targetPoint(page, 'Field Target');
    await clickTarget(page, 'Field Offline');
    return {page, counts};
  };
  const saved = 'Open snapshot KDMX-2024-05-25';
  const current = () => {
    if (!location.hash.startsWith('#scene=')) return null;
    const scene = JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/')));
    return scene.radar_sources?.[0]?.object;
  };
  const {page} = await open('#goto=KDMX,-93.7,41.7,7,2024-05-25T17:09:00Z');
  await page.waitForFunction(current, {timeout: 30000});
  await clickTarget(page, 'Save field snapshot');
  await targetPoint(page, saved);
  const volumes = await page.evaluate(() => new Promise((resolve, reject) => {
    const db = indexedDB.open('hookecho-packs');
    db.onerror = reject;
    db.onsuccess = () => {
      const req = db.result.transaction('packs').objectStore('packs').get('KDMX-2024-05-25');
      req.onsuccess = () => resolve(JSON.parse(req.result).volumes);
      req.onerror = reject;
    };
  }));
  assert.deepEqual(volumes, [4,5,6,7,8,9].map(i => 'KDMX20240525_170' + i + '00_V06'));
  await page.close();
  networkState.offline = true;
  const {page: offline, counts} = await open('');
  await clickTarget(offline, saved);
  await offline.waitForFunction(current, {timeout: 30000});
  assert(volumes.includes(await offline.evaluate(current)));
  networkState.offline = false;
  await new Promise(resolve => setTimeout(resolve, 1800));
  assert(volumes.includes(await offline.evaluate(current)));
  assert.equal(counts.radarRequests.filter(url => decodeURIComponent(url).includes('2024/05/25')).length, 0);
  await context.close();
  console.log('Compass six-frame save, offline playback and reconnect passed');
}
