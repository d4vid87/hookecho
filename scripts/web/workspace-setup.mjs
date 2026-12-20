// Exercise onboarding through the viewer's real mouse, keyboard and touch handlers.
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import {installUiTargets, targetPoint} from './fixtures/ui.mjs';
import {radarUrl} from '../../site/src/data/radar-link.mjs';

const base = new URL(process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:4357/');
base.search = base.hash = '';
const browser = await puppeteer.launch({
  headless: true, executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'],
});
try {
  for (const scenario of ['desktop', 'touch phone', 'saved place', 'GPS', 'homepage', 'embed', 'bulletin']) {
    const phone = scenario === 'touch phone';
    const context = await browser.createBrowserContext();
    const page = await context.newPage();
    if (scenario === 'GPS') {
      await context.overridePermissions(base.origin, ['geolocation']);
      await page.setGeolocation({longitude: -97.29, latitude: 35.33});
    }
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.setViewport(phone ? {width: 393, height: 852, isMobile: true, hasTouch: true}
      : {width: 1392, height: 960});
    await page.setBypassServiceWorker(true);
    if (phone) await page.emulateMediaFeatures([{name: 'prefers-reduced-motion', value: 'reduce'}]);
    await installUiTargets(page);
    await page.evaluateOnNewDocument(() => {
      Object.defineProperty(navigator, 'gpu', {value: undefined});
    });
    // Keep the starting view deterministic and exercise setup even with feeds offline.
    await page.setRequestInterception(true);
    page.on('request', request => {
      const url = new URL(request.url());
      if (url.pathname === '/geo.json') return request.respond({status: 200, body: 'null'});
      if (/^https?:$/.test(url.protocol) && (url.origin !== base.origin || url.pathname.startsWith('/proxy/'))) {
        return request.abort('internetdisconnected');
      }
      return request.continue();
    });

    const visible = async name => {
      const {x, y} = await targetPoint(page, name);
      assert(x > 0 && x < page.viewport().width && y > 0 && y < page.viewport().height,
        scenario + ': ' + name + ' is outside the viewport');
      return {x, y};
    };
    const settle = () => page.evaluate(() => new Promise(resolve =>
      requestAnimationFrame(() => requestAnimationFrame(resolve))));
    const click = async name => {
      // Let egui size the sheet and position its controls before sampling the hit point.
      await targetPoint(page, name);
      await settle();
      const {x, y} = await visible(name);
      if (phone) await page.touchscreen.tap(x, y);
      else await page.mouse.click(x, y, {delay: 50});
      await settle();
    };
    const expectMap = async () => {
      await visible('Map controls');
      await settle();
      assert.equal(await page.$eval('#radar-tour', el => el.textContent), '');
      assert(!await page.evaluate(() => !!globalThis.__hookechoUiTargets.controls['Choose theme']));
    };
    const capture = async name => {
      if (process.env.SETUP_SHOTS) await page.screenshot({path: process.env.SETUP_SHOTS + '/' + scenario + name + '.png'});
    };
    const persisted = async (layout, colorway) => {
      await page.waitForFunction((l,t) => {
        const s = JSON.parse(localStorage.getItem('hookecho-settings'));
        return s?.setup_done && s.layout === l && s.colorway === t;
      }, {timeout: 20000}, layout, colorway);
    };
    const start = async url => {
      await page.goto(url, {waitUntil: 'domcontentloaded'});
      await visible('Choose theme');
      await settle();
    };
    if (scenario === 'embed' || scenario === 'bulletin') {
      await page.goto(base.href + (scenario === 'embed' ? '?embed' : '?bulletin=fixture'), {waitUntil:'domcontentloaded'});
      await expectMap();
    } else if (scenario === 'homepage') {
      const place = {site:'KFWS',lon:-96.9,lat:32.8};
      const link = embed => {
        const {search,hash} = new URL(radarUrl(place,embed));
        return base.href + search + hash;
      };
      await page.goto(link(true), {waitUntil:'domcontentloaded'});
      await expectMap();
      await start(link(false));
      await click('Choose theme');
      await click('Choose location');
      await click('Use linked location');
      await expectMap();
      await persisted('Harbor', 'Signal');
    } else {
      const saved = scenario === 'saved place';
      if (saved) await page.evaluateOnNewDocument(() => {
        if (location.protocol === 'about:') return;
        if (!localStorage.getItem('hookecho-settings')) localStorage.setItem('hookecho-settings',
          JSON.stringify({markers:[{id:'one',name:'Office',lon:-97.3,lat:35.33,home:false,alert_radius_mi:20}]}));
      });
      await start(base.href);
      await capture('-layout');
      if (saved) {
        await click('Analysis');
        await click('Tandem');
      }
      await click('Choose theme');
      await visible('Signal');
      await capture('-theme');
      if (saved) await click('Dusk');
      await click('Choose location');
      await visible('Use my location');
      await capture('-place');
      if (saved) await click('Office');
      else if (scenario === 'GPS') await click('Use my location');
      else {
        if (!phone) {
          await click('Search workspace locations');
          await page.keyboard.type('KTLX');
          await click('Search');
        }
        const station = await page.waitForFunction(() => Object.keys(globalThis.__hookechoUiTargets.controls)
          .find(s => s.startsWith('KTLX ')), {timeout:15000});
        await click(await station.jsonValue());
      }
      await expectMap();
      await persisted(saved ? 'Tandem' : 'Harbor', saved ? 'Dusk' : 'Signal');
      await capture('-map');
      await visible('Dual panes');
      await visible('Four panes');
      await page.goto('about:blank');
      await page.goto(base.href, {waitUntil:'domcontentloaded'});
      await expectMap();
      if (saved) {
        await page.waitForFunction(() => location.hash.startsWith('#scene=') &&
          JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))).workspace.panes.length === 2);
      } else if (scenario === 'GPS') {
        assert.equal(await page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).default_site), 'KTLX');
      } else if (!phone) {
        await click('Map controls');
        await click('Layout & theme');
        await click('Choose theme');
        await click('Choose location');
        await click('Keep current location');
        await expectMap();
        await start(base.href + '?tour');
      }
    }
    assert.deepEqual(errors, []);
    await context.close();
    console.log('Passed workspace setup on ' + scenario);
  }
} finally {
  await browser.close();
}
