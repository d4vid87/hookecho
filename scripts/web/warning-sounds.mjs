// Silent end-to-end check of live feed delivery, saved radii and the warning mute switch.
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import {fixtureRadar} from './fixtures/radar.mjs';
import {installUiTargets, targetPoint} from './fixtures/ui.mjs';

const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:8773/';
const browser = await puppeteer.launch({headless: true, executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--mute-audio', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader']});
async function checkWarnings(phone) {
  const page = await browser.newPage();
  await page.setViewport(phone ? {width: 393, height: 852, isMobile: true, hasTouch: true}
    : {width: 1280, height: 900});
  await page.setBypassServiceWorker(true);
  await installUiTargets(page);
  await page.evaluateOnNewDocument(phone => {
    Object.defineProperty(navigator, 'gpu', {value: undefined});
    // Chromium's temporary install banner can cover the saved place on a phone.
    window.addEventListener('beforeinstallprompt', event => {
      event.preventDefault();
      event.stopImmediatePropagation();
    });
    localStorage.setItem('hookecho-settings', JSON.stringify({
      setup_done: true, seeded_workspaces: true, default_site: 'KTLX',
      radar_feed: 'ArchiveOnly', radar_workspace: true, ui_scale: 1,
      ...(!phone && {warn_sound: 'Chime', storm_warn_sound: 'StormChime', emergency_sound: 'Eas'}),
      markers: [
        {id: 'home', name: 'Home', lat: 35.47, lon: -97.51, home: true, alert_radius_mi: 5},
        {id: 'other', name: phone ? 'Cabin' : 'Work', lat: 33, lon: -96, alert_radius_mi: 10},
      ],
    }));
    globalThis.tones = [];
    globalThis.stops = 0;
    HTMLMediaElement.prototype.play = async function () {
      if (this.src.includes('/severe-warning-chime-')) globalThis.tones.push('deep chime');
      if (!this.src.startsWith('data:audio/wav')) return;
      const pcm = Uint8Array.from(atob(this.src.split(',')[1]), c => c.charCodeAt(0));
      const view = new DataView(pcm.buffer);
      globalThis.tones.push(view.getUint32(40, true) / view.getUint32(28, true));
    };
    HTMLMediaElement.prototype.pause = function () {
      if (this.src.startsWith('data:audio/wav')) ++globalThis.stops;
    };
  }, phone);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  const alert = (id, event, lon, lat = 33) => ({
    type: 'Feature',
    geometry: {type: 'Polygon', coordinates: [[[lon, lat - .1], [lon + .2, lat - .1],
      [lon + .2, lat + .1], [lon, lat + .1], [lon, lat - .1]]]},
    properties: {id, event, areaDesc: 'Fixture', status: 'Actual',
      sent: new Date().toISOString(), expires: new Date(Date.now() + 1800000).toISOString()},
  });
  const feed = [alert('existing', 'Flood Warning', -96.1)];
  let requests = 0;
  await fixtureRadar(page, {emptyOverlays: true, vector: true,
    vectorResponse: () => ({status: 200, contentType: 'application/json',
      body: JSON.stringify({tiles: [base + 'vector-fixture/{z}/{x}/{y}.pbf']})}),
    alertsResponse: () => {
      requests++;
      return {status: 200, contentType: 'application/geo+json', headers: {'Cache-Control': 'no-store'},
        body: JSON.stringify({type: 'FeatureCollection', features: feed})};
    },
  });
  await page.goto(new URL('#goto=KTLX,-97.51,35.47,8', base).href, {waitUntil: 'domcontentloaded'});
  const click = async name => {
    await targetPoint(page, name);
    await new Promise(resolve => setTimeout(resolve, 300));
    const {x, y} = await targetPoint(page, name);
    await (phone ? page.touchscreen.tap(x, y) : page.mouse.click(x, y));
    await new Promise(resolve => setTimeout(resolve, 500));
  };
  await targetPoint(page, phone ? 'More tools' : 'Places');
  await new Promise(resolve => setTimeout(resolve, 1500));
  assert(requests > 0, 'loaded initial feed');
  const refresh = async () => {
    const before = requests;
    if (phone) await click('More tools');
    await click('Places');
    await click('View radar at Home');
    await new Promise(resolve => setTimeout(resolve, 1200));
    assert(requests > before, 'place selection refreshed feed');
  };
  const sounds = () => page.evaluate(() => globalThis.tones);
  feed.push(alert('watch', 'Tornado Watch', -96.1), alert('advisory', 'Wind Advisory', -96.1),
    alert('outside', 'Tornado Warning', -95.75));
  await refresh();
  assert.deepEqual(await sounds(), [], 'initial, non-warning and distant alerts are quiet');
  // About six miles from Work or Cabin, well outside the map at Home. Two pieces of one alert.
  for (const lon of [-95.9, -95.88]) {
    const warning = alert('new', 'Flood Warning', lon);
    // The watch being replaced can be first in the bulletin.
    if (phone) warning.properties.parameters = {VTEC: [
      '/O.UPG.KFWD.FA.A.0010.261215T2012Z-261215T2345Z/',
      '/O.NEW.KFWD.FA.W.0011.261215T2012Z-261215T2345Z/',
    ]};
    feed.push(warning);
  }
  await refresh();
  await page.waitForFunction(() => globalThis.tones.length > 0, {timeout: 5000});
  assert.deepEqual(await sounds(), [8], 'one eight-second attention signal');
  if (phone) await click('More tools');
  await click(phone ? 'Controls' : 'Map controls');
  await click('Settings');
  await click('Warning preferences');
  await click('Mute warning tone');
  await page.waitForFunction(() => globalThis.stops > 0, {timeout: 5000});
  await click('Close controls');
  feed.push(alert('muted', 'Severe Thunderstorm Warning', -96.1));
  await refresh();
  assert.deepEqual(await sounds(), [8], 'mute and repeated refresh are quiet');
  assert.deepEqual(errors, []);
  await page.close();
  console.log(phone ? 'Phone' : 'Desktop', 'saved-place audio, duration and interruption verified without playback.');
}
try {
  await checkWarnings(false);
  await checkWarnings(true);
} finally {
  await browser.close();
}
