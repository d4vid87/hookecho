import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import {fixtureRadar} from './fixtures/radar.mjs';
import {installUiTargets, targetPoint} from './fixtures/ui.mjs';

const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:8773/';
const warning = {
  type: 'Feature',
  geometry: {type: 'Polygon', coordinates: [[[-99, 35], [-91, 35], [-91, 42], [-99, 42], [-99, 35]]]},
  properties: {id: 'urn:fixture:lightweight-national', event: 'Tornado Warning', areaDesc: 'National map fixture',
    sent: new Date(Date.now() - 60000).toISOString(), expires: new Date(Date.now() + 1800000).toISOString(),
    status: 'Actual', urgency: 'Immediate', severity: 'Extreme', certainty: 'Observed'},
};
const json = value => ({status: 200, contentType: 'application/geo+json', body: JSON.stringify(value)});
const sites = {KINX: [-95.5647, 36.1750], KTLX: [-97.2778, 35.3331], KFWS: [-97.3031, 32.5731]};

// In the first pane, the central map starts after the navigation's bottom margin and panel inset.
// Use the rendered camera, since a warning or station handoff can move it before the next tap.
async function mapPoint(page, [lon, lat]) {
  return page.evaluate(([lon, lat]) => {
    const frames = globalThis.__hookechoMapTrace.frames;
    const [, , , zoom, centerX, centerY, width, height] = frames.findLast(frame => frame[1] === 0);
    const nav = globalThis.__hookechoUiTargets.controls['Local radar'][0];
    const canvas = document.getElementById('hookecho');
    const rect = canvas.getBoundingClientRect();
    const worldHeight = 0.5 - Math.asinh(Math.tan(lat * Math.PI / 180)) / (2 * Math.PI);
    const scale = 256 * 2 ** zoom;
    const x = 8 + width / 2 + ((lon + 180) / 360 - centerX) * scale;
    const y = nav.y + nav.h + 14 + height / 2 + (worldHeight - centerY) * scale;
    return {x: rect.left + x * nav.scale * rect.width / canvas.width,
      y: rect.top + y * nav.scale * rect.height / canvas.height};
  }, [lon, lat]);
}

const browser = await puppeteer.launch({headless: true, executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader']});
try {
  for (const phone of [false, true]) {
    const context = await browser.createBrowserContext();
    try {
      const page = await context.newPage();
      await page.setViewport(phone ? {width: 393, height: 852, isMobile: true, hasTouch: true} : {width: 1280, height: 900});
      await page.setBypassServiceWorker(true);
      await installUiTargets(page);
      await page.evaluateOnNewDocument(() => {
        Object.defineProperty(navigator, 'gpu', {value: undefined});
        localStorage.setItem('hookecho-settings', JSON.stringify({
          setup_done: true, seeded_workspaces: true, default_site: 'KTLX',
          radar_feed: 'ArchiveOnly', radar_workspace: true, ui_scale: 1, mute_alerts: true,
          markers: [{id: 'home', name: 'Home', lat: 35.47, lon: -97.51, home: true}],
        }));
        globalThis.__hookechoMapTraceEnabled = true;
        globalThis.readTestScene = () => location.hash.startsWith('#scene=')
          ? JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))) : null;
      });
      const errors = [];
      const radarRequests = [];
      let mrmsRequests = 0;
      page.on('pageerror', error => errors.push(error.message));
      page.on('request', request => {
        const url = new URL(request.url());
        if (url.href.includes('nexrad-level2.s3.amazonaws.com') || url.href.includes('nexrad-level3.s3.amazonaws.com')) {
          radarRequests.push(decodeURIComponent(url.href));
        }
      });
      await fixtureRadar(page, {emptyOverlays: true, vector: true, loopFrames: true,
        // The canned listing cannot decode a current Level III scan. Hold it while the
        // test confirms the site handoff, before the feed recovery can pick a nearby site.
        networkState: {delayLevel3BaseListingMs: 2500},
        vectorResponse: async () => ({
          status: 200, contentType: 'application/json',
          body: JSON.stringify({tiles: [base + 'vector-fixture/{z}/{x}/{y}.pbf']}),
        }),
        alertsResponse: () => json({type: 'FeatureCollection', features: [warning]}),
        mrmsResponse: () => {
          mrmsRequests++;
          return {status: 200, contentType: 'application/xml', body: '<ListBucketResult/>'};
        },
      });
      const tap = (x, y) => phone ? page.touchscreen.tap(x, y) : page.mouse.click(x, y);
      const click = async name => { const {x, y} = await targetPoint(page, name); await tap(x, y); };
      const where = async (fn, ...args) => page.waitForFunction(fn, {timeout: 30000}, ...args);
      const tapMap = async coords => { const {x, y} = await mapPoint(page, coords); await tap(x, y); };
      const selectSite = async (site, panes) => {
        const before = radarRequests.length;
        const requested = page.waitForRequest(request => {
          const url = decodeURIComponent(request.url());
          return (url.includes('nexrad-level2.s3.amazonaws.com') && url.includes(site))
            || (url.includes('nexrad-level3.s3.amazonaws.com') && url.includes(`${site.slice(1)}_N0`));
        });
        const selected = where((site, panes) => {
          const view = readTestScene()?.workspace;
          return view?.panes.length === panes && view.panes.every(pane => pane.site === site && pane.show_radar)
            && view.overlays_on.includes('RadarSites') && readTestScene()?.time_mode === 'live';
        }, site, panes);
        await Promise.all([tapMap(sites[site]), requested, selected]);
        assert(radarRequests.length > before, 'selecting a marker requested radar data');
      };
      const url = new URL(base);
      url.hash = 'goto=KTLX,-97.51,35.47,8';
      await page.goto(url.href, {waitUntil: 'domcontentloaded'});
      await targetPoint(page, 'Local radar');
      await targetPoint(page, 'Warning details');
      await where(() => readTestScene()?.workspace.panes.length === 1);
      console.log(phone ? 'phone opens local radar' : 'desktop opens local radar');
      await click('Analysis mode');
      await where(() => {
        const view = readTestScene()?.workspace;
        return view?.panes.length === 2 && view.link_cameras && view.link_times
          && view.panes[0].moment === 'Velocity' && view.panes[1].moment === 'Reflectivity'
          && globalThis.__hookechoMapTrace?.frames.some(frame => frame[1] === 1);
      });
      console.log('both linked panes rendered');
      await new Promise(resolve => setTimeout(resolve, 500));
      await click('Swap correlation coefficient');
      await where(() => readTestScene()?.workspace.panes[1]?.moment === 'CorrelationCoefficient');
      console.log('swapped second pane to correlation coefficient');
      await targetPoint(page, 'Previous scan in both panes');
      await click('Previous scan in both panes');
      await where(() => readTestScene()?.time_mode === 'exact');
      console.log('stepped the linked timeline');
      await click('National Overview');
      await where(() => {
        const view = readTestScene()?.workspace;
        return view?.panes.length === 1 && view.panes[0].show_radar === false && view.panes[0].fields_on.includes('mrms.composite-reflectivity')
          && readTestScene()?.filters.outlook_day === 0;
      });
      console.log('national MRMS mode without outlooks');
      // Pick a point inside the synthetic warning, well away from any radar marker.
      await tapMap([-92.4, 40.1]);
      await where(() => {
        const view = readTestScene()?.workspace;
        return view?.panes.length === 1 && view.panes[0].show_radar === true && view.panes[0].zoom > 3.5
          && readTestScene()?.time_mode === 'live';
      });
      console.log('warning tap opened live local radar');
      await selectSite('KINX', 1);
      console.log('local map marker switches the live radar');
      if (!phone) {
        await click('Analysis mode');
        await where(() => readTestScene()?.workspace.panes.length === 2);
        await selectSite('KTLX', 2);
        console.log('Analysis map marker switches both linked radars');
        await click('National Overview');
        await where(() => {
          const pane = readTestScene()?.workspace.panes[0];
          const lastMap = globalThis.__hookechoMapTrace?.frames.findLast(frame => frame[1] === 0);
          return pane?.show_radar === false && lastMap && Math.abs(lastMap[3] - pane.zoom) < 0.01;
        });
        await selectSite('KFWS', 1);
        console.log('national map marker opens the selected live radar');
      }
      assert(mrmsRequests > 0, 'national mode requested the MRMS mosaic');
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  }
} finally {
  await browser.close();
}
