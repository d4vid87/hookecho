// HOOKECHO_BASE_URL=http://127.0.0.1:4357/ node scripts/web/places.mjs [desk|phone]
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import {fixtureRadar} from './fixtures/radar.mjs';
import {installUiTargets, targetPoint} from './fixtures/ui.mjs';

const base = new URL(process.env.HOOKECHO_BASE_URL || 'http://127.0.0.1:4357/');
base.hash = 'goto=KTLX,-97.44,35.21,9';
const store = {
  name: "Milo's", lat: '35.2156', lon: '-97.4492',
  display_name: "Milo's, 302, Example Road, Campus Corner, Norman, Cleveland County, Oklahoma, 73069, United States",
  address: {shop: "Milo's", house_number: '302', road: 'Example Road', hamlet: 'Campus Corner',
    town: 'Norman', state: 'Oklahoma', postcode: '73069', country_code: 'us'},
};
const query = 'milos norman ok';
const corrected = "milo's norman ok";
const label = "Milo's, Norman, OK";
const result = "Milo's, 302 Example Road, Norman, OK 73069";
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
const browser = await puppeteer.launch({headless: true, executablePath: process.env.CHROME_BIN,
  args: ['--mute-audio', '--no-sandbox', '--disable-dev-shm-usage', '--enable-unsafe-swiftshader',
    '--use-gl=angle', '--use-angle=swiftshader']});

try {
  for (const tag of process.argv.length > 2 ? process.argv.slice(2) : ['desk', 'phone']) {
    const phone = tag === 'phone';
    const ctx = await browser.createBrowserContext();
    const page = await ctx.newPage();
    const errors = [], searches = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.setViewport(phone ? {width: 393, height: 852, isMobile: true, hasTouch: true}
      : {width: 1392, height: 960});
    await page.setBypassServiceWorker(true);
    await installUiTargets(page);
    await page.evaluateOnNewDocument(() => {
      Object.defineProperty(navigator, 'gpu', {value: undefined});
      localStorage.setItem('hookecho-settings', JSON.stringify({
        setup_done: true, seeded_workspaces: true, default_site: 'KTLX', radar_workspace: true,
        ui_scale: 1, mute_alerts: true, markers: [
          {id: 'home', name: 'Home', lat: 35.21, lon: -97.44, home: true, alert_radius_mi: 10},
          {id: 'park', name: 'Park', lat: 35.23, lon: -97.47, home: false, alert_radius_mi: 5},
        ],
      }));
    });
    await fixtureRadar(page, {
      appOrigin: base.origin, emptyOverlays: true, networkState: {offline: true},
      // Intercept both providers, even if a routing regression tries to use Census.
      geocodeResponse: url => {
        const q = url.searchParams.get('q');
        searches.push([url.pathname, q, url.searchParams.get('countrycodes')]);
        return {status: 200, contentType: 'application/json', headers: {'Cache-Control': 'no-store'},
          body: JSON.stringify(q === corrected ? [store] : [])};
      },
    });
    const click = async name => {
      await targetPoint(page, name);
      // Wait through the sheet's initial measuring pass even on a busy software GPU.
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const {x, y} = await targetPoint(page, name);
      if (phone) await page.touchscreen.tap(x, y);
      else await page.mouse.click(x, y, {delay: 70});
      await delay(200);
    };
    const verify = async miles => {
      await page.waitForFunction(radius => JSON.parse(localStorage.getItem('hookecho-settings'))
        .markers.find(m => m.icon === 'builtin:work')?.alert_radius_mi === radius, {timeout: 10000}, miles);
      const markers = await page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).markers);
      assert.equal(markers.length, 3);
      assert.deepEqual(markers.map(m => [m.name, m.alert_radius_mi]), [['Home', 10], ['Park', 5], [label, miles]]);
      assert(markers[0].home && !markers[2].home);
      assert.equal(markers[2].lat, Number(store.lat));
      assert.equal(markers[2].lon, Number(store.lon));
    };
    const snapshot = async name => {
      if (process.env.SCREENSHOTS) await page.screenshot({path: `${process.env.SCREENSHOTS}/places-${tag}-${name}.png`});
    };
    const openPlaces = async () => {
      if (phone) await click('More tools');
      await click('Places');
    };
    try {
      await page.goto(base.href, {waitUntil: 'domcontentloaded'});
      if (phone) await click('More tools');
      await click(phone ? 'Map tools' : 'Quick map tools');
      await click('Pen');
      if (phone) await click('Done drawing');
      await openPlaces();
      await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Done drawing']);
      await click('Business, U.S. address, city or ZIP code');
      await page.keyboard.type(query, {delay: 15});
      await click('Find place');
      await targetPoint(page, result);
      assert.deepEqual(searches, [query, corrected].map(q => ['/proxy/nominatim.openstreetmap.org/search', q, 'us']));
      await snapshot('result');
      await click('Save ' + result);
      await click('Work');
      // Save without choosing a preset to check the default for a new place.
      await targetPoint(page, label + ' watch radius 20 mi');
      await click('Save place');
      await verify(20);
      await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Save place']);
      await openPlaces();
      await targetPoint(page, 'Home radius');
      // The Work card can be below the fold after the briefing rows load.
      if (phone) {
        // Use a real swipe so a later touch won't change the browser's input mode.
        for (let swipe = 0; swipe < 2; swipe++) {
          await page.touchscreen.touchStart(180, 680);
          for (let y = 655; y >= 315; y -= 20) {
            await page.touchscreen.touchMove(180, y);
            await delay(35);
          }
          await delay(150);
          await page.touchscreen.touchEnd();
          await delay(350);
        }
      } else {
        const {x, y} = await targetPoint(page, 'Place map style');
        await page.mouse.move(x, y + 140);
        await page.mouse.wheel({deltaY: 1200});
      }
      await delay(450);
      await targetPoint(page, 'Park watch radius 20 mi');
      await snapshot('radii');
      await click(label + ' watch radius 50 mi');
      await verify(50);
      await click(label + ' watch radius 20 mi');
      await verify(20);
      await click('Park watch radius 20 mi');
      await page.waitForFunction(() => JSON.parse(localStorage.getItem('hookecho-settings'))
        .markers.find(m => m.id === 'park')?.alert_radius_mi === 20);
      assert.deepEqual(await page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings'))
        .markers.map(m => m.alert_radius_mi)), [10, 20, 20]);
      assert.deepEqual(errors, []);
      console.log(tag, 'business search and independent Home, custom and Work radii passed');
    } catch (error) {
      await snapshot('failure');
      throw error;
    } finally {
      await ctx.close();
    }
  }
} finally {
  await browser.close();
}
