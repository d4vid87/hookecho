// Exercise the shipping viewer with a fresh browser profile and a known station.
// No live tropical activity or NHC connectivity required.
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import {fixtureRadar} from './fixtures/radar.mjs';
import {installUiTargets, targetPoint} from './fixtures/ui.mjs';

const base = new URL(process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:4357/');
base.hash = 'goto=KTLX,-97.51,35.47,8';
const headers = {'Access-Control-Allow-Origin': '*', 'Cache-Control': 'no-store'};
const json = value => ({status: 200, headers, contentType: 'application/json', body: JSON.stringify(value)});
const storm = {
  id: 'al012026', name: 'Example', binNumber: 'AT1', classification: 'HU',
  intensity: '75', pressure: 978, latitudeNumeric: 26, longitudeNumeric: -90,
  publicAdvisory: {url: 'https://www.nhc.noaa.gov/text/example-advisory.shtml'},
  forecastDiscussion: {url: 'https://www.nhc.noaa.gov/text/example-discussion.shtml'},
};
const layers = ['Forecast Cone', 'Forecast Points', 'Forecast Wind Radii']
  .map((suffix, i) => ({name: 'AT1 ' + suffix, id: i + 1}));
const features = (geometry, properties) => json({
  type: 'FeatureCollection', features: [{type: 'Feature', geometry, properties}],
});
const polygon = {type: 'Polygon', coordinates: [[[-90, 26], [-84, 33], [-86, 35], [-90, 26]]]};
// Give the viewer a real date label as well as a forecast hour, in feed order.
const track = [
  [-90, 26, 0, 75, '8 AM Thu'],
  [-89, 27, 6, 100, '2 PM Thu'],
  [-88, 28, 12, 85, '8 PM Thu'],
  [-87, 30, 24, 60, '8 AM Fri'],
  [-85, 34, 48, 45, '8 AM Sat'],
];
const browser = await puppeteer.launch({
  headless: true, executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'],
});
try {
  for (const phone of [false, true]) {
    const context = await browser.createBrowserContext();
    const page = await context.newPage();
    const errors = [], requests = [];
    let active = false;
    page.on('pageerror', e => errors.push(e.message));
    await page.setViewport(phone ? {width: 393, height: 852, isMobile: true, hasTouch: true}
      : {width: 1392, height: 960});
    await page.setBypassServiceWorker(true);
    await installUiTargets(page);
    await page.evaluateOnNewDocument(() => {
      Object.defineProperty(navigator, 'gpu', {value: undefined});
      if (location.hash.startsWith('#goto=') && !localStorage.getItem('hookecho-settings')) {
        localStorage.setItem('hookecho-settings', JSON.stringify({setup_done: true}));
      }
      globalThis.scene = () => location.hash.startsWith('#scene=')
        ? JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))) : null;
    });
    await fixtureRadar(page, {
      emptyOverlays: true, vector: true, loopFrames: true,
      vectorResponse: () => json({tiles: [base.origin + '/vector-fixture/{z}/{x}/{y}.pbf']}),
      tropicalResponse: ({pathname, searchParams}) => {
        requests.push(pathname);
        if (pathname.endsWith('/CurrentStorms.json')) return json({activeStorms: active ? [storm] : []});
        if (pathname.endsWith('/NHC_tropical_weather/MapServer')) return json({layers});
        if (pathname.includes('NHC_PeakStormSurge/')) return features(polygon, {name: 'greater than 3 feet'});
        if (pathname.endsWith('/1/query')) return features(polygon, {});
        if (pathname.endsWith('/2/query')) return json({
          type: 'FeatureCollection',
          features: track.map(([lon, lat, tau, maxwind, datelbl]) => ({
            type: 'Feature', geometry: {type: 'Point', coordinates: [lon, lat]},
            properties: {tau, maxwind, datelbl},
          })),
        });
        if (pathname.endsWith('/3/query')) {
          assert.equal(searchParams.get('where'), 'radii=50', 'Only fetch the selected wind threshold');
          return features(polygon, {radii: 50, tau: 12});
        }
        if (pathname.endsWith('.shtml')) return {
          status: 200, headers, contentType: 'text/html', body: '<pre>Fixture bulletin for Example</pre>',
        };
        errors.push('Unexpected NHC request ' + pathname);
        return {status: 404};
      },
    });
    const waitFor = fn => page.waitForFunction(fn, {timeout: 15000});
    // The Layers sheet scrolls independently from the map. Sweep's playback
    // shelf can put the surge switch below the fold even on desktop.
    const scrollDetails = async () => {
      await new Promise(resolve => setTimeout(resolve, 400));
      if (!phone) {
        const {x, y} = await targetPoint(page, 'Refresh tropical data');
        await page.mouse.move(x, y);
        await page.mouse.wheel({deltaY: 180});
        await new Promise(resolve => setTimeout(resolve, 350));
        return;
      }
      await page.touchscreen.touchStart(206, 588);
      for (let step = 1; step <= 10; step++) {
        await page.touchscreen.touchMove(206, 588 - step * 15);
        await new Promise(resolve => setTimeout(resolve, 28));
      }
      await new Promise(resolve => setTimeout(resolve, 140));
      await page.touchscreen.touchEnd();
      await new Promise(resolve => setTimeout(resolve, 350));
    };
    const click = async name => {
      await targetPoint(page, name);
      // Wait for egui's anchored sheet or drawer to settle after a content change.
      await new Promise(resolve => setTimeout(resolve, 300));
      const {x, y} = await targetPoint(page, name);
      assert(x > 0 && x < page.viewport().width && y > 0 && y < page.viewport().height, name);
      if (phone) await page.touchscreen.tap(x, y);
      else await page.mouse.click(x, y, {delay: 50});
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    };
    await page.goto(base.href, {waitUntil: 'domcontentloaded'});
    await waitFor(() => scene()?.time_mode === 'live');
    const initial = await page.evaluate(() => scene().workspace);
    assert.equal(initial.panes.length, 1);
    assert.equal(initial.panes[0].site, 'KTLX');
    assert.equal(initial.panes[0].show_radar, true);
    assert.deepEqual(initial.panes[0].fields_on, [], 'Local radar starts station-only');
    assert(!initial.overlays_on.includes('Tropical'), 'Tropical starts off');
    await click('Layers');
    for (const name of ['Storm tracks', 'Surface obs', 'Satellite', 'Tropical']) {
      await targetPoint(page, name);
      await targetPoint(page, 'Toggle ' + name);
    }
    assert.deepEqual(requests, [], 'Opening Layers alone must not poll NHC');
    await Promise.all([
      page.waitForResponse(response => response.url().includes('CurrentStorms.json')),
      click('Tropical'),
    ]);
    await waitFor(() => scene().workspace.overlays_on.includes('Tropical'));
    await targetPoint(page, 'Refresh tropical data');
    // On phones the full-size wind targets sit below the storm summary.
    await scrollDetails();
    await click('50 kt');
    await waitFor(() => scene().products.tropical_wind_kt === 50);
    // The search row can leave only a sliver of the surge toggle in the scroll viewport.
    const surgeVisible = () => globalThis.__hookechoUiTargets.controls['Potential storm surge']?.[0].h >= 32;
    if (!await page.evaluate(surgeVisible)) await scrollDetails();
    await waitFor(surgeVisible);
    await click('Potential storm surge');
    await waitFor(() => scene().products.tropical_wind_kt === 50 && scene().products.tropical_surge);
    assert.equal(requests.length, 1, 'No optional map downloads off-season');

    active = true;
    await click('Refresh tropical data');
    await targetPoint(page, 'Show Example on map');
    for (const path of ['MapServer/1/query', 'MapServer/2/query', 'MapServer/3/query', 'NHC_PeakStormSurge/']) {
      assert(requests.some(url => url.includes(path)), 'Missing tropical layer ' + path);
    }
    await click('NHC advisory');
    await targetPoint(page, 'Close');
    assert(requests.some(url => url.endsWith('example-advisory.shtml')), 'Advisory for selected storm');
    await click('Close');
    await click('Layers');
    await scrollDetails();
    await targetPoint(page, 'NHC discussion');
    await click('Show Example on map');
    await waitFor(() => {
      const {site, lon, lat, zoom} = scene().workspace.panes[0];
      return site === 'KTLX' && Math.abs(lon + 87.5) < 0.001 && Math.abs(lat - 30.08) < 0.02
        && zoom > 5 && zoom < 7;
    });
    // Start a fresh navigation without a scene carrying the previous overlay.
    // An explicit choice should survive a reload and remain local to this view.
    await waitFor(() => JSON.parse(localStorage.getItem('hookecho-settings'))?.weather_layers?.[0].tropical);
    await page.goto('about:blank');
    await page.goto(base.href, {waitUntil: 'domcontentloaded'});
    await waitFor(() => scene()?.workspace.overlays_on.includes('Tropical'));
    for (const view of ['National Overview', 'Quad Pane']) {
      if (!phone) await click(view);
      else if (view === 'National Overview') {
        await click('More tools');
        await click('National');
      } else {
        await click('Local radar');
        await click('Compare');
        await click('Four panes');
      }
      if (view === 'National Overview') {
        await waitFor(() => scene()?.workspace.panes[0].fields_on.includes('mrms.composite-reflectivity'));
      } else {
        await waitFor(() => scene()?.workspace.panes.length === 4);
      }
      // On phones Compare splits the existing local map in place. National
      // and the desktop Analysis workspace still have independent settings.
      const shared = phone && view === 'Quad Pane';
      assert.equal(await page.evaluate(() => scene().workspace.overlays_on.includes('Tropical')), shared,
        shared ? 'Adding panes must retain the local overlay' : view + ' has independent layer settings');
      await click('Layers');
      await targetPoint(page, 'Toggle Tropical');
      await click('Close Layers');
    }
    if (phone) {
      await click('Choose panes');
      await click('Single pane');
    } else await click('Local radar');
    await waitFor(() => scene()?.workspace.overlays_on.includes('Tropical'));
    await click('Layers');
    await click('Toggle Tropical');
    await waitFor(() => !scene().workspace.overlays_on.includes('Tropical'));
    await waitFor(() => JSON.parse(localStorage.getItem('hookecho-settings')).weather_layers[0].tropical === false);
    assert.deepEqual(errors, []);
    await context.close();
    console.log('Passed tropical layers on ' + (phone ? 'touch phone' : 'desktop'));
  }
} finally {
  await browser.close();
}
