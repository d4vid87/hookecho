// HOOKECHO_BASE_URL=http://127.0.0.1:4357/ node scripts/web/alert-loading.mjs
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import {fixtureRadar} from './fixtures/radar.mjs';
import {clickTarget, installUiTargets, targetPoint} from './fixtures/ui.mjs';

const base = new URL(process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:4357/');
base.hash = 'goto=KTLX,-97.51,35.47,6.35';
const geojson = features => ({status: 200, contentType: 'application/geo+json',
  headers: {'Cache-Control': 'no-store'}, body: JSON.stringify({type: 'FeatureCollection', features})});
const zones = [];
const alerts = ['Tornado Warning', 'Tornado Watch', 'Wind Advisory'].map((event, i) => {
  const id = 'urn:fixture:loading-' + i;
  const x = -98 + i * 0.4;
  const geometry = {type: 'Polygon', coordinates: [[[x, 35.3], [x + 0.3, 35.3],
    [x + 0.3, 35.6], [x, 35.6], [x, 35.3]]]};
  if (i) zones.push({type: 'Feature', geometry, properties: {cap_id: i === 1 ? 'https://api.weather.gov/alerts/' + id : id}});
  return {type: 'Feature', geometry: i ? null : geometry, properties: {
    id, event, areaDesc: 'Fixture ' + i, status: 'Actual', urgency: 'Immediate',
    severity: 'Severe', certainty: 'Observed', sent: new Date(Date.now() - 60000).toISOString(),
    expires: new Date(Date.now() + 1800000).toISOString(),
    affectedZones: i ? ['https://api.weather.gov/zones/county/OKC00' + i] : [],
  }};
});

const browser = await puppeteer.launch({headless: true, executablePath: process.env.CHROME_BIN,
  args: ['--mute-audio', '--no-sandbox', '--disable-dev-shm-usage', '--enable-unsafe-swiftshader',
    '--use-gl=angle', '--use-angle=swiftshader']});
try {
  const page = await browser.newPage();
  await page.setViewport({width: 1280, height: 900});
  await page.setBypassServiceWorker(true);
  await installUiTargets(page);
  await page.evaluateOnNewDocument(() => {
    Object.defineProperty(navigator, 'gpu', {value: undefined});
    localStorage.setItem('hookecho-settings', JSON.stringify({setup_done: true,
      seeded_workspaces: true, default_site: 'KTLX', radar_workspace: true, mute_alerts: true}));
  });
  // Release NOAA geometry only after the inline warning is already readable.
  let releaseZones;
  const paused = new Promise(resolve => { releaseZones = resolve; });
  let outage = false;
  const layers = new Set();
  const backup = alerts.map(({geometry, properties: p}, i) => ({
    type: 'Feature', geometry: geometry || zones[i - 1].geometry,
    properties: {objectid: i + 1, cap_id: p.id, prod_type: p.event, wfo: 'KOUN',
      issuance: p.sent, expiration: p.expires, idp_filedate: Date.now()},
  }));
  const counts = await fixtureRadar(page, {
    appOrigin: base.origin, emptyOverlays: true, networkState: {offline: true},
    alertsResponse: () => outage ? {status: 503, body: 'Unavailable'} : geojson(alerts),
    alertZonesResponse: async url => {
      if (!outage) { await paused; return geojson(zones); }
      assert(url.searchParams.get('outFields').includes('prod_type'));
      const layer = url.pathname.split('/').at(-2);
      layers.add(layer);
      return geojson(layer === '0' ? backup.slice(0, 1) : backup);
    },
  });
  await page.goto(base.href, {waitUntil: 'domcontentloaded'});
  await clickTarget(page, 'Open weather alerts');
  await targetPoint(page, 'Read Tornado Warning');
  releaseZones();
  await clickTarget(page, 'Watch');
  await targetPoint(page, 'Read Tornado Watch');
  await clickTarget(page, 'Advisory');
  await targetPoint(page, 'Read Wind Advisory');
  await clickTarget(page, 'Warning');
  await targetPoint(page, 'Read Tornado Warning');
  assert(counts.alertsRequests.length > 0);
  console.log('Inline warning appears before zone geometry and stays available alongside the watch and advisory.');
  outage = true;
  await page.goto('about:blank');
  await page.goto(base.href, {waitUntil: 'domcontentloaded'});
  await clickTarget(page, 'Open weather alerts');
  await targetPoint(page, 'Read Tornado Warning');
  await clickTarget(page, 'Watch');
  await targetPoint(page, 'Read Tornado Watch');
  await clickTarget(page, 'Advisory');
  await clickTarget(page, 'Read Wind Advisory');
  await targetPoint(page, 'Check alerts at weather.gov');
  assert.deepEqual(layers, new Set(['0', '1']));
  await clickTarget(page, 'Close alert panel');
  await clickTarget(page, 'Map controls');
  await clickTarget(page, 'Monitor mode');
  await clickTarget(page, 'Open monitor bulletin');
  await targetPoint(page, 'Check alerts at weather.gov');
  console.log('NWS 503 recovered via both NOAA map layers with warning, watch and advisory detail.');
  // Leave the backup card open during the automatic retry. It must upgrade to the CAP
  // bulletin without further clicks or a page refresh.
  outage = false;
  await page.waitForFunction(() => globalThis.__hookechoUiTargets?.controls['Open alert bulletin']?.length,
    {timeout: 65000});
  console.log('The open card recovered the official bulletin automatically after retry.');
  await page.close();

  // Lite's compact canvas only draws storm warnings, never county watches or advisories.
  const lite = await browser.newPage();
  const liteUrl = new URL('/lite/?site=KTLX&zoom=6', base);
  outage = true;
  const responses = await fixtureRadar(lite, {
    appOrigin: base.origin, networkState: {offline: true},
    alertsResponse: () => outage ? {status: 503, body: 'Unavailable'} : geojson([]),
    alertZonesResponse: url => {
      assert(url.pathname.endsWith('/0/query'));
      return geojson(backup);
    },
  });
  await lite.goto(liteUrl.href, {waitUntil: 'domcontentloaded'});
  await lite.waitForFunction(() => /NOAA backup.*1 Tornado/.test(document.querySelector('#warns')?.textContent));
  assert(!/Watch|Advisory/.test(await lite.$eval('#warns', el => el.textContent)));
  outage = false;
  await lite.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
  await lite.waitForFunction(() => document.querySelector('#warns')?.textContent === '');
  assert.equal(responses.alertsRequests.length, 2);
  console.log('Lite shows only the supported backup warnings and accepts a clear scoped primary on recovery.');
} finally {
  await browser.close();
}
