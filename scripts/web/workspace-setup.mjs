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
  for (const scenario of ['station', 'defaults', 'desktop', 'mobile tab', 'touch phone', 'saved place', 'GPS', 'homepage', 'embed', 'bulletin']) {
    const phone = scenario === 'touch phone';
    const customize = scenario === 'desktop';
    const defaults = ['Layers', 'Mrms', 'Spc', 'Places', 'Colors', 'Forecast', 'Controls', 'MapTools', 'Field', 'Broadcast'];
    const extras = ['SPC outlook', 'Map tools', 'Map & colors', 'Controls', 'MRMS'];
    const context = await browser.createBrowserContext();
    const page = await context.newPage();
    if (scenario === 'GPS') {
      await context.overridePermissions(base.origin, ['geolocation']);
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
      if (url.pathname === '/proxy/nominatim.openstreetmap.org/search') {
        return request.respond({status: 200, contentType: 'application/json', body: JSON.stringify([{
          name: 'Norman', lat:'35.2156', lon:'-97.4492',
          display_name:'Norman, Oklahoma, United States',
          address:{city:'Norman',state:'Oklahoma',country_code:'us'},
        }])});
      }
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
    // Toolbar and pin tests use Full map, available in the gallery after setup.
    const openFullMap = async () => {
      await page.waitForSelector('.rd-templates', {visible: true});
      await page.click('.rd-templates');
      await page.waitForSelector('.rt-full-map', {visible: true});
      await page.click('.rt-full-map');
      await page.waitForSelector('.rr-start', {visible: true});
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
    const phoneLayout = async (layout, colorway = 'Midnight') => {
      await page.waitForFunction((layout, colorway) => {
        const s = JSON.parse(localStorage.getItem('hookecho-settings'));
        return s?.setup_done && s.phone_layout === layout && s.layout === 'Sweep'
          && s.colorway === colorway && s.default_site === 'KTLX';
      }, {timeout: 20000}, layout, colorway);
    };
    const choices = ['Midnight', 'Arc', 'Beacon', 'Reel', 'Tandem'];
    const start = async url => {
      await page.goto(url, {waitUntil: 'domcontentloaded'});
      await visible('Choose theme');
      await page.waitForSelector('#he-setup[open]');
      assert.equal(await page.$eval('.su-star', a => a.href + ' ' + a.target + ' ' + a.rel),
        'https://github.com/d4vid87/hookecho _blank noopener noreferrer');
      assert.equal(await page.$eval('#su-layout', el=>el.options.length),phone ? 5 : 10);
      assert.equal(await page.$('.su-custom'), null);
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
        Mrms: 'MRMS mosaic', Spc: 'SPC Outlook', Field: 'Toggle Field mode', Broadcast: 'Broadcast'};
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
    if (scenario === 'station') {
      // Accept the defaults without a template URL or a change event on either selector.
      await start(base.href);
      assert.equal(await page.$eval('#su-layout', el => el.value), 'station');
      await click('Choose theme');
      await click('Choose location');
      await click('KTLX');
      const expectStation = async () => {
        await page.waitForSelector('[data-mode="use"][data-template-id="station"] .rd-palettes', {visible:true});
        await persisted('Sweep', 'Midnight');
        assert.equal(await page.evaluate(() => document.documentElement.dataset.colorway), 'Midnight');
        assert.equal(await page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).default_site), 'KTLX');
        assert.equal(await page.$('#he-setup'), null);
      };
      await expectStation();
      await page.waitForSelector('.rd-transport button[title="Pause loop"]:enabled', {visible:true});
      await capture('-map');
      await page.goto('about:blank');
      await page.goto(base.href, {waitUntil:'domcontentloaded'});
      await expectStation();
    } else if (scenario === 'mobile tab') {
      await start(base.href + '?setup');
      await click('Mobile');
      assert.deepEqual(await page.$$eval('#su-layout option', nodes=>nodes.map(n=>n.value)),choices);
      const controls = await page.$$eval('#he-setup [data-target]',nodes=>nodes.map(n=>n.dataset.target));
      for (const legacy of ['Pocket', 'Relay', 'Fieldbook', 'Customize top bar']) {
        assert(!controls.includes(legacy), legacy + ' should be absent from mobile setup');
      }
      for (const choice of choices) {
        await page.select('#su-layout',choice);
        const name = choice.toLowerCase();
        await page.waitForFunction(name => performance.getEntriesByType('resource')
          .some(r => r.name.includes('/dist/interface-' + name + '-') && r.decodedBodySize > 0), {}, name);
        await settle();
        await capture('-' + name);
      }
      await click('Choose theme');
      await visible('Orbit');
      await click('Choose location');
      await visible('Use my location');
      await click('Back');
      await visible('Ridge');
      await click('Back');
      await visible('Mobile');
      await click('Choose theme');
      await click('Choose location');
      await click('KTLX');
      await expectMap(true);
      await visible('Pause radar loop');
      await phoneLayout('Tandem');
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
      await page.select('#su-layout','Arc');
      await click('Cancel changes');
      await expectMap();
      await phoneLayout('Tandem');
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
      await openFullMap();
      await expectMap();
      await persisted('Sweep', 'Midnight');
    } else {
      const saved = scenario === 'saved place';
      if (saved) await page.evaluateOnNewDocument(() => {
        if (location.protocol === 'about:') return;
        if (!localStorage.getItem('hookecho-settings')) localStorage.setItem('hookecho-settings',
          JSON.stringify({markers:[{id:'one',name:'Office',lon:-97.3,lat:35.33,home:false,alert_radius_mi:20}]}));
      });
      // The setup wizard must leave existing shortcut choices untouched.
      if (customize) await page.evaluateOnNewDocument(() => {
        if (location.protocol !== 'about:' && !localStorage.getItem('hookecho-settings')) {
          localStorage.setItem('hookecho-settings', JSON.stringify({toolbar: {pins: ['Places', 'Layers', 'Forecast']}}));
        }
      });
      await start(base.href);
      await capture('-layout');
      if (phone) {
        assert.deepEqual(await page.$$eval('#su-layout option', nodes=>nodes.map(n=>n.value)),choices);
        await visible('Choose theme');
        assert.equal(await page.$eval('.su-weather',el=>getComputedStyle(el).display),'none');
      }
      if (!phone) {
        const controls = await page.evaluate(() => Object.keys(globalThis.__hookechoUiTargets.controls));
        for (const name of ['Analysis', 'Desk', 'Tandem', 'Sweep', 'Prism']) {
          assert(!controls.includes(name), name + ' should not be a desktop layout option');
        }
      }
      await click('Choose theme');
      await visible('Midnight');
      for (const theme of ['Blue Hour', 'Dusk', 'Porcelain', 'Graphite', 'Tungsten',
        'Glacier', 'Electric', 'Mist', 'Front Page', 'Ridge', 'Orbit']) await visible(theme);
      if (!phone) await capture('-theme');
      if (saved) await click('Dusk');
      await click('Choose location');
      await visible('Use my location');
      await capture('-place');
      if (customize) {
        await click('Search workspace locations');
        await page.keyboard.type('Norman OK');
        await page.keyboard.press('Enter');
        await page.waitForFunction(()=>document.querySelector('.su-results button')?.textContent.includes('Norman'));
        await page.click('.su-results button');
        await page.waitForFunction(()=>JSON.parse(localStorage.getItem('hookecho-settings'))?.default_site==='KTLX');
      }
      else if (saved) await click('Office');
      else if (scenario === 'GPS') {
        // Set the fix after navigation. Mobile emulation can reset an earlier override.
        await page.setGeolocation({longitude: 0, latitude: 0, accuracy: 10});
        for (let attempt = 0; attempt < 2; attempt++) {
          await click('Use my location');
          await page.waitForFunction(() => document.querySelector('.su-error')?.textContent.includes('Outside NEXRAD')
            && !document.querySelector('.su-cancel').disabled, {timeout: 6000});
        }
        await page.setGeolocation({longitude: -97.29, latitude: 35.33, accuracy: 10});
        await click('Use my location');
      }
      else {
        if (!phone) {
          await click('Search workspace locations');
          await page.keyboard.type('KTLX');
          await click('Search');
        }
        await click('KTLX');
      }
      if (!phone) await openFullMap();
      await expectMap();
      // The feeds are offline here. A location choice must arm playback
      // immediately, and Pause must work even before the first scan arrives.
      await visible('Pause radar loop');
      await click('Pause radar loop');
      await visible('Play radar loop');
      await persisted('Sweep', saved ? 'Dusk' : 'Midnight');
      if (scenario === 'defaults' || phone) {
        assert.equal(await page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).theme),
          'Midnight', 'fresh profiles persist Midnight for dialogs as well as the workspace');
      }
      await capture('-map');
      if (scenario === 'defaults') {
        // Editing just the theme and layout must respect an explicit Pause.
        await click('Map controls');
        await click('Layout & theme');
        await click('Choose theme');
        await click('Choose location');
        await click('Keep current location');
        if (!phone) await openFullMap();
        await expectMap();
        await visible('Play radar loop');
      }
      if (phone) {
        await phoneLayout('Midnight');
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
        // An explicit Full map choice must reopen with the complete desktop header.
        await persisted('Sweep', 'Midnight');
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
        await click('Midnight');
        await phoneLayout('Midnight');
        await expectMap();
        await click('More tools');
        await click('Set up workspace');
        await page.waitForSelector('#su-layout');
        await page.select('#su-layout','Beacon');
        await click('Choose theme');
        await click('Ridge');
        await click('Choose location');
        await click('Keep current location');
        if (!phone) await openFullMap();
        await expectMap();
        await phoneLayout('Beacon', 'Ridge');
        await page.waitForFunction(() => location.hash.startsWith('#scene=') &&
          JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/')))
            .workspace.panes.every(p => p.basemap === 'ridge'));
      }
      if (customize) {
        await checkPins(['Places', 'Layers', 'Forecast']);
        await click('Quad Pane');
        await visible('Analysis map 3');
        await click('Edit top bar');
        for (const name of extras) await click('Pin ' + name);
        await click('Pin Field mode');
        await click('Pin Broadcast');
        await capture('-all-pins');
        await click('Save pins');
        const all = ['Places', 'Layers', 'Forecast', 'Spc', 'MapTools', 'Colors', 'Controls', 'Mrms', 'Field', 'Broadcast'];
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
        const broadcast = await visible('Broadcast');
        assert(settings.y < mosaic.y && mosaic.y < field.y && field.y < broadcast.y,
          'More must preserve the saved pin order');
        await click('Toggle Field mode');
        await visible('Back to map controls');
        await click('Close controls');
        await page.setViewport(wide);
        // Chromium can resize before egui publishes its next set of hit targets.
        // Wait for the wide ribbon before reading positions from separate frames.
        await page.waitForFunction(width => {
          const controls = globalThis.__hookechoUiTargets.controls;
          const edit = controls['Edit top bar']?.[0];
          return edit && edit.x + edit.w > width - 24 && !controls.Tools;
        }, {}, wide.width);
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
        for (const name of ['Places', 'Layers', 'Forecast tools', ...extras, 'Field mode', 'Broadcast']) await click('Pin ' + name);
        await click('Save pins');
        await checkPins([]);
        await page.reload({waitUntil:'domcontentloaded'});
        await checkPins([]);
        assert(!(await page.evaluate(() => globalThis.__hookechoUiTargets.controls.Broadcast)),
          'hiding Broadcast persists across reloads');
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
        await page.waitForFunction(() => !document.querySelector('[data-target="Save pins"]') && !globalThis.__hookechoUiTargets.controls['Save pins']);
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
        if (!phone) await openFullMap();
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
