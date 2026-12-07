// Use the same archived NOAA volumes as the radar motion harness.
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import {gunzipSync} from 'node:zlib';
import puppeteer from 'puppeteer';
import {fixtureRadar} from './fixtures/radar.mjs';
import {clickTarget, installUiTargets, targetPoint} from './fixtures/ui.mjs';

const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:8765/';
const date = '2013-05-20';
const times = ['201229', '201643', '202058', '202928', '203346'];
const volumes = Object.fromEntries(await Promise.all(times.map(async time => {
  const name = `KTLX20130520_${time}_V06.gz`;
  const local = process.env.RADAR_FRAME_DIR;
  const compressed = local ? await fs.readFile(path.join(local, name)) : await fetch(
    `https://unidata-nexrad-level2.s3.amazonaws.com/2013/05/20/KTLX/${name}`,
    {signal: AbortSignal.timeout(60000)},
  ).then(async response => { assert(response.ok, `${name}: ${response.status}`); return Buffer.from(await response.arrayBuffer()); });
  return [time, gunzipSync(compressed)];
})));
volumes['202511'] = null; // Advertise the closest revision scan, then return a confirmed 404.
const at = time => `${date}T${time}:00Z`;
const warning = (status, begin, end, west) => ({type: 'Feature', properties: {
  status, eventid: 26, phenomena: 'TO', significance: 'W', wfo: 'OUN', locations: 'Moore [OK]',
  utc_issue: at('20:15'), utc_expire: at('20:45'), utc_polygon_begin: at(begin), utc_polygon_end: at(end),
  product_id: `20130520${begin.replace(':', '')}-KOUN-WFUS54-TOROUN`,
}, geometry: {type: 'Polygon', coordinates: [[[west, 35.15], [west + 0.25, 35.15], [west, 35.4], [west, 35.15]]]}});
const changes = [warning('NEW', '20:15', '20:23', -97.65), warning('CON', '20:23', '20:32', -97.6), warning('CAN', '20:32', '20:45', -97.6)];
const browser = await puppeteer.launch({headless: true, executablePath: process.env.CHROME_BIN ?? '/usr/bin/chromium',
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader']});
try {
  const page = await browser.newPage();
  await page.setViewport({width: 1280, height: 900});
  await page.setBypassServiceWorker(true);
  await installUiTargets(page);
  await page.evaluateOnNewDocument(() => {
    localStorage.setItem('hookecho-settings', JSON.stringify({setup_done: true, seeded_workspaces: true,
      default_site: 'KTLX', radar_feed: 'ArchiveOnly', radar_workspace: true, ui_scale: 1}));
  });
  const requests = await fixtureRadar(page, {emptyOverlays: true, recordedVolumes: volumes,
    recordedDates: Object.fromEntries(Object.keys(volumes).map(time => [time, date])), warningArchiveResponse: url => ({
      status: 200, contentType: 'application/geo+json', headers: {'Access-Control-Allow-Origin': '*'},
      body: JSON.stringify({type: 'FeatureCollection', features: url.pathname.endsWith('sbw.py') ? [] : changes}),
    })});
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.goto(new URL(`#goto=KTLX,-97.45,35.27,8,${date}T20:12:29Z`, base).href, {waitUntil: 'domcontentloaded'});
  await page.waitForFunction(() => Object.keys(globalThis.__hookechoUiTargets?.controls ?? {}).some(name =>
    name === 'Full playback controls' || name.startsWith('Warning issued · ')), {timeout: 90000});
  if (await page.evaluate(() => Boolean(globalThis.__hookechoUiTargets.controls['Full playback controls']))) {
    await clickTarget(page, 'Full playback controls');
  }
  await page.evaluate(async () => {
    const url = performance.getEntriesByType('resource').find(entry => /\/dist\/hookecho-[a-f0-9]+\.js$/.test(new URL(entry.name).pathname))?.name;
    const {radar_trace} = await import(url);
    globalThis.warningTestPaint = () => {
      const events = JSON.parse(radar_trace());
      const token = events.findLast(event => event.stage === 'paint_recorded' && event.details.pane === 0)?.details.token;
      return events.find(event => event.stage === 'upload_requested' && event.details.token === token)?.details.object;
    };
  });
  for (const [label, scan] of [['issued', '201643'], ['revised', '202928'], ['cancelled', '203346'], ['issued', '201643']]) {
    const prefix = `Warning ${label} · Tornado Warning · `;
    const marker = await (await page.waitForFunction(prefix => Object.keys(globalThis.__hookechoUiTargets?.controls ?? {})
      .find(name => name.startsWith(prefix)), {timeout: 30000}, prefix)).jsonValue();
    await clickTarget(page, marker);
    await targetPoint(page, 'Open warning archive record');
    await page.waitForFunction(scan => globalThis.warningTestPaint()?.includes(`_${scan}_`), {timeout: 30000}, scan);
    if (label === 'revised') {
      await clickTarget(page, 'Show changes');
      await page.waitForFunction(() => {
        const labels = Object.keys(globalThis.__hookechoUiTargets?.controls ?? {});
        return labels.some(label => label.startsWith('Added ')) && labels.some(label => label.startsWith('Removed '));
      }, {timeout: 15000});
      await clickTarget(page, 'Hide changes');
    }
    await clickTarget(page, 'Close alert panel');
  }
  assert(requests.warningArchiveRequests.some(url => url.includes('sbw_interval.geojson')));
  assert(requests.radarRequests.some(url => url.includes('_202511_')), 'the missing candidate must be requested');
  assert.deepEqual(errors, []);
  console.log('Warning history opens Map Margin, displays added and removed footprints, and seeks past a missing radar volume.');
} finally {
  await browser.close();
}
