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
  for (const scenario of ['desktop', 'mobile tab', 'touch phone', 'saved place', 'GPS', 'homepage', 'embed', 'bulletin']) {
    const phone = scenario === 'touch phone';
    const customize = scenario === 'desktop';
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
    const expectMap = async (phoneMode = phone) => {
      await page.waitForFunction(() => document.getElementById('radar-tour')?.textContent === ''
        && !globalThis.__hookechoUiTargets.controls['Choose theme']);
      await settle();
      await visible(phoneMode ? 'Switch interface' : 'Map controls');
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
    const phoneLayout = async (layout, colorway = 'Signal') => {
      await page.waitForFunction((layout, colorway) => {
        const s = JSON.parse(localStorage.getItem('hookecho-settings'));
        return s?.setup_done && s.phone_layout === layout && s.layout === 'Sweep'
          && s.colorway === colorway && s.default_site === 'KTLX';
      }, {timeout: 20000}, layout, colorway);
    };
    const choices = ['Cove', 'Arc', 'Beacon', 'Reel', 'Tandem'];
    const start = async url => {
      await page.goto(url, {waitUntil: 'domcontentloaded'});
      await visible('Choose theme');
      await settle();
    };
    const customBar = async hidden => {
      await page.waitForFunction(hidden => {
        const bar = JSON.parse(localStorage.getItem('hookecho-settings'))?.toolbar;
        const targets = globalThis.__hookechoUiTargets.controls;
        return bar?.hidden === hidden && bar.order.slice(0, 3).join() === 'Controls,National,Radar'
          && bar.disabled.join() === 'Analysis' && !targets['Analysis mode']
          && Boolean(targets['Map controls']) !== hidden && targets['Switch interface'];
      }, {timeout: 15000}, hidden);
      await visible('Choose radar product');
    };
    if (scenario === 'mobile tab') {
      await start(base.href + '?setup');
      await click('Mobile');
      for (const name of choices) await visible(name);
      const controls = await page.evaluate(() => Object.keys(globalThis.__hookechoUiTargets.controls));
      for (const legacy of ['Pocket', 'Relay', 'Fieldbook', 'Customize bottom bar']) {
        assert(!controls.includes(legacy), legacy + ' belongs in desktop setup');
      }
      for (const choice of choices) {
        if (choice !== 'Cove') await click(choice);
        const name = choice.toLowerCase();
        await page.waitForFunction(name => performance.getEntriesByType('resource')
          .some(r => r.name.includes('/dist/interface-' + name + '-') && r.decodedBodySize > 0), {}, name);
        await settle();
        await capture('-' + name);
      }
      await click('Choose theme');
      await click('Dusk');
      await click('Choose location');
      const station = await page.waitForFunction(() => Object.keys(globalThis.__hookechoUiTargets.controls)
        .find(s => s.startsWith('KTLX ')), {timeout:15000});
      await click(await station.jsonValue());
      await expectMap(true);
      await phoneLayout('Tandem', 'Dusk');
      await visible('Swap panes');
      await capture('-map');
      await page.goto('about:blank');
      await page.goto(base.href, {waitUntil:'domcontentloaded'});
      await visible('Swap panes');
      await click('Switch interface');
      await click('Return to desktop');
      await expectMap();
      await visible('Dual panes');
      await page.waitForFunction(() => !JSON.parse(localStorage.getItem('hookecho-settings')).phone_on_desktop);
      await click('Map controls');
      await click('Layout & theme');
      await click('Mobile');
      await click('Arc');
      await click('Cancel changes');
      await expectMap();
      await phoneLayout('Tandem', 'Dusk');
    } else if (scenario === 'embed' || scenario === 'bulletin') {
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
      await persisted('Sweep', 'Signal');
    } else {
      const saved = scenario === 'saved place';
      if (saved) await page.evaluateOnNewDocument(() => {
        if (location.protocol === 'about:') return;
        if (!localStorage.getItem('hookecho-settings')) localStorage.setItem('hookecho-settings',
          JSON.stringify({markers:[{id:'one',name:'Office',lon:-97.3,lat:35.33,home:false,alert_radius_mi:20}]}));
      });
      await start(base.href);
      await capture('-layout');
      if (phone) {
        for (const name of choices) await visible(name);
        assert(!await page.evaluate(() => !!globalThis.__hookechoUiTargets.controls['Sweep']));
      }
      if (saved) {
        await click('Analysis');
        await click('Tandem');
      }
      if (customize) {
        await click('Customize bottom bar');
        await visible('Save bottom bar');
        await settle();
        await capture('-editor');
        await click('All buttons');
        await visible('Show Previous scan on bottom bar');
        await click('This view');
        await click('Move Radar down');
        await click('Show Analysis on bottom bar');
        const {x, y} = await visible('Drag Controls');
        const first = await visible('Drag National Overview');
        await page.mouse.move(x, y);
        await page.mouse.down();
        await settle();
        for (let i = 1; i <= 5; i++) {
          const next = y + (first.y - y) * i / 5;
          await page.mouse.move(x, next);
          await settle();
        }
        await page.mouse.up();
        await settle();
        assert((await visible('Drag Controls')).y < (await visible('Drag National Overview')).y);
        await click('Save bottom bar');
      }
      await click('Choose theme');
      await visible('Signal');
      if (phone) {
        for (const theme of ['Midnight', 'Dusk', 'Porcelain', 'Graphite', 'Tungsten',
          'Glacier', 'Electric', 'Mist', 'Front Page']) await visible(theme);
      }
      await capture('-theme');
      if (customize) {
        await click('Customize bottom bar');
        await click('Reset bottom bar');
        await click('Cancel bottom bar');
      }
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
      await persisted(saved ? 'Tandem' : 'Sweep', saved ? 'Dusk' : 'Signal');
      await capture('-map');
      if (phone) {
        await phoneLayout('Cove');
        for (const name of ['Arc', 'Beacon', 'Reel', 'Tandem']) {
          await click('Switch interface');
          for (const choice of choices) await visible(choice);
          await click(name);
          await phoneLayout(name);
          await expectMap();
        }
      } else {
        await visible('Dual panes');
        await visible('Four panes');
      }
      await page.goto('about:blank');
      await page.goto(base.href, {waitUntil:'domcontentloaded'});
      await expectMap();
      if (phone) {
        await phoneLayout('Tandem');
        await visible('Swap panes');
        await click('Switch interface');
        await click('Cove');
        await phoneLayout('Cove');
        await expectMap();
        await click('More tools');
        await click('Set up workspace');
        await click('Beacon');
        await click('Choose theme');
        await click('Dusk');
        await click('Choose location');
        await click('Keep current location');
        await expectMap();
        await phoneLayout('Beacon', 'Dusk');
      }
      if (customize) {
        await customBar(false);
        await click('Switch interface');
        await click('Customize bottom bar');
        await click('Show bottom bar');
        await click('Save bottom bar');
        await customBar(true);
        await page.reload({waitUntil:'domcontentloaded'});
        await customBar(true);
        await capture('-hidden');
        await click('Switch interface');
        await click('Customize bottom bar');
        await click('Show bottom bar');
        await click('Save bottom bar');
        await customBar(false);
        const {x, y} = await visible('Map controls');
        await page.mouse.click(x, y, {button:'right'});
        await visible('Save bottom bar');
        await page.keyboard.press('Escape');
        // Wait for egui to retire the modal before sending another map shortcut.
        await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Save bottom bar']);
        await settle();
        await page.keyboard.press('t');
        await click('Reset bottom bar');
        await click('Save bottom bar');
        await visible('Analysis mode');
      }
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
