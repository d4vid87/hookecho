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
  for (const scenario of ['defaults', 'desktop', 'mobile tab', 'touch phone', 'saved place', 'GPS', 'homepage', 'embed', 'bulletin']) {
    const phone = scenario === 'touch phone';
    const customize = scenario === 'desktop';
    const defaults = ['Layers', 'Mrms', 'Spc', 'Places', 'Colors', 'Forecast', 'Controls', 'MapTools', 'Field'];
    const extras = ['SPC outlook', 'Map tools', 'Map & colors', 'Controls', 'MRMS'];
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
      await visible(phoneMode ? 'Switch interface' : new URL(page.url()).searchParams.has('embed') ? 'Map controls' : 'Edit top bar');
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
    const checkPins = async names => {
      await page.waitForFunction(names => {
        const pins = JSON.parse(localStorage.getItem('hookecho-settings'))?.toolbar?.pins;
        return pins && pins.join() === names.join();
      }, {timeout: 15000}, names);
      await visible('Choose radar product');
      const tools = await visible('Edit top bar');
      const targets = {Layers: 'Layers', Forecast: 'Forecast tools', Places: 'Places',
        MapTools: 'Quick map tools', Colors: 'Map & colors', Controls: 'Map controls',
        Mrms: 'MRMS mosaic', Spc: 'SPC Outlook', Field: 'Toggle Field mode'};
      assert((await visible('Quad Pane')).y < tools.y);
      let last = 0;
      for (const name of names) {
        const {x,y} = await visible(targets[name]);
        assert(x > last && x < tools.x && Math.abs(y-tools.y) < 3);
        last = x;
      }
      const product = await visible('Choose radar product');
      const source = await visible('Radar detail');
      const tilt = await visible('Radar tilt');
      assert(product.x < source.x && source.x < tilt.x && tilt.x < tools.x);
      assert(product.y === source.y && source.y === tilt.y && Math.abs(product.y - tools.y) < 20,
        'Inset groups the product, source and tilt in the shortcut row');
    };
    if (scenario === 'mobile tab') {
      await start(base.href + '?setup');
      await click('Mobile');
      for (const name of choices) await visible(name);
      const controls = await page.evaluate(() => Object.keys(globalThis.__hookechoUiTargets.controls));
      for (const legacy of ['Pocket', 'Relay', 'Fieldbook', 'Customize top bar']) {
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
      await visible('Dual Pane');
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
      if (!phone) {
        const controls = await page.evaluate(() => Object.keys(globalThis.__hookechoUiTargets.controls));
        for (const name of ['Analysis', 'Desk', 'Tandem', 'Sweep', 'Prism']) {
          assert(!controls.includes(name), name + ' should not be a desktop layout option');
        }
      }
      if (customize) {
        await click('Customize top bar');
        await visible('Save pins');
        await settle();
        await capture('-editor');
        const rows = ['Layers', 'MRMS', 'SPC outlook', 'Places', 'Map & colors', 'Forecast tools', 'Controls', 'Map tools', 'Field mode'];
        let last = 0;
        for (const name of rows) {
          const {y} = await visible('Pin ' + name);
          assert(y > last, name + ' in default pin order');
          last = y;
        }
        for (const name of [...extras, 'Field mode']) await click('Pin ' + name);

        await click('Move Places up');
        assert((await visible('Pin Places')).y < (await visible('Pin Layers')).y);
        await click('Save pins');
      }
      await click('Choose theme');
      await visible('Signal');
      if (phone) {
        for (const theme of ['Midnight', 'Dusk', 'Porcelain', 'Graphite', 'Tungsten',
          'Glacier', 'Electric', 'Mist', 'Front Page']) await visible(theme);
      }
      await capture('-theme');
      if (customize) {
        await click('Customize top bar');
        await click('Reset pins');
        await click('Cancel pins');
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
      await persisted('Sweep', saved ? 'Dusk' : 'Signal');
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
        await visible('Dual Pane');
        await visible('Quad Pane');
      }
      await page.goto('about:blank');
      await page.goto(base.href, {waitUntil:'domcontentloaded'});
      await expectMap();
      if (scenario === 'defaults') {
        // A clean install must reach the complete desktop header without a preview URL.
        await persisted('Sweep', 'Signal');
        await checkPins(defaults);
        for (const name of ['Station replay date', 'Station previous scan', 'Station next scan',
          'Restart radar loop', 'Radar detail', 'Radar tilt', 'Adjust station gate filter']) {
          await visible(name);
        }
        let previousX = 0;
        for (const name of ['Local radar', 'National Overview', 'Dual Pane', 'Quad Pane',
          'Locate with GPS', 'Live mode', 'Archive scans', 'Open weather alerts', 'Hide shortcuts']) {
          const {x, y} = await visible(name);
          assert(x > previousX && y < 58, name + ' is out of order in the Clearline header');
          previousX = x;
        }
        const station = await visible('Station replay date');
        await click('Hide shortcuts');
        await visible('Show shortcuts');
        assert(!(await page.evaluate(() => globalThis.__hookechoUiTargets.controls['Edit top bar'])));
        for (const name of ['Live mode', 'Archive scans', 'Open weather alerts']) await visible(name);
        assert((await visible('Station replay date')).y > station.y,
          'folding moves the station controls into a compact floating window');
        assert((await visible('Choose radar product')).x < (await visible('Radar tilt')).x);
        assert((await visible('3D map')).y < station.y + 35, 'the map expands into the folded row');
        await click('Show shortcuts');
        await checkPins(defaults);
        assert.equal((await visible('Station replay date')).y, station.y);
      }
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
        await checkPins(['Places', 'Layers', 'Forecast']);
        await click('Quad Pane');
        await visible('Analysis map 3');
        await click('Edit top bar');
        for (const name of extras) await click('Pin ' + name);
        await click('Pin Field mode');
        await capture('-all-pins');
        await click('Save pins');
        const all = ['Places', 'Layers', 'Forecast', 'Spc', 'MapTools', 'Colors', 'Controls', 'Mrms', 'Field'];
        await page.waitForFunction(all => JSON.parse(localStorage.getItem('hookecho-settings'))
          ?.toolbar?.pins?.join() === all.join(), {timeout: 15000}, all);
        await visible('SPC Outlook');
        await visible('MRMS mosaic');
        await capture('-quad-pins');
        await click('Local radar');
        await checkPins(all);
        // The share URL updates after the map, so wait for the single-pane scene.
        await page.waitForFunction(() => location.hash.startsWith('#scene=') &&
          JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))).workspace.panes.length === 1);
        await page.reload({waitUntil:'domcontentloaded'});
        await checkPins(all);
        // Overflow pins move into More. Keep their saved order even
        // when they belong to different groups in the unpinned catalog.
        const wide = page.viewport();
        await page.setViewport({...wide, width: 700});
        await visible('Tools');
        await click('Tools');
        const settings = await visible('Map controls');
        const mosaic = await visible('MRMS mosaic');
        const field = await visible('Toggle Field mode');
        assert(settings.y < mosaic.y && mosaic.y < field.y, 'More must preserve the saved pin order');
        await click('Toggle Field mode');
        await visible('Back to map controls');
        await click('Close controls');
        await page.setViewport(wide);
        await checkPins(all);
        await click('Toggle Field mode');
        await visible('Back to map controls');
        await visible('Pick target');
        await click('Field Watch');
        await visible('Set field pin');
        await click('Field Route');
        await visible('Add field stops');
        await click('Field Log');
        await click('Log Rain');
        await visible('Export observations');
        await click('Undo observation');
        await click('Field Offline');
        await click('Field Target');
        await visible('Pick target');
        await visible('Close controls');
        await capture('-field-mode');
        await click('Toggle Field mode');
        await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Close controls']);
        await click('Edit top bar');
        for (const name of ['Places', 'Layers', 'Forecast tools', ...extras, 'Field mode']) await click('Pin ' + name);
        await click('Save pins');
        await checkPins([]);
        await page.reload({waitUntil:'domcontentloaded'});
        await checkPins([]);
        // On a cold reload the first geometry can precede an interactive canvas.
        const pass = await page.evaluate(() => globalThis.__hookechoUiTargets.pass);
        await page.waitForFunction(first => !document.getElementById('boot')
          && globalThis.__hookechoUiTargets.pass >= first + 2, {}, pass);
        await capture('-unpinned');
        await click('Tools');
        // An empty ribbon still exposes every tool in More.
        let previous = await visible('Tools');
        for (const name of ['Layers', 'Forecast tools', 'Places']) {
          const current = await visible(name);
          assert(current.y - previous.y >= 40, name + ' overlaps the preceding menu item');
          previous = current;
        }
        await click('Toggle Field mode');
        await visible('Back to map controls');
        await click('Close controls');
        await settle();
        await click('Edit top bar');
        await visible('Save pins');
        await page.keyboard.press('Escape');
        await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Save pins']);
        await settle();
        await page.keyboard.press('t');
        await click('Reset pins');
        await click('Save pins');
        await checkPins(defaults);
        await capture('-default-pins');
      }
      if (saved) {
        await page.waitForFunction(() => location.hash.startsWith('#scene=') &&
          JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))).workspace.panes.length === 1);
        await visible('Choose radar product');
        assert(await page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings'))
          .markers.some(m => m.id === 'one' && m.name === 'Office')));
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
