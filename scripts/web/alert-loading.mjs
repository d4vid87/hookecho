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
  const counts = await fixtureRadar(page, {
    appOrigin: base.origin, emptyOverlays: true, networkState: {offline: true},
    alertsResponse: () => geojson(alerts),
    alertZonesResponse: async () => { await paused; return geojson(zones); },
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
} finally {
  await browser.close();
}
