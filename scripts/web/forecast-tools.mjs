// Run against the standard viewer locally or on the release preview.
// Leave layout and forecast preferences at their shipping defaults.
// Deliberately start in Radar. Entering National from the short station card
// previously clipped the timeline and made Compare unreachable.
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import {installUiTargets, targetPoint} from './fixtures/ui.mjs';

const base = new URL(process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:4357/');
base.hash = 'goto=KTLX,-97.51,35.47,8';
const browser = await puppeteer.launch({
  headless: true, executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'],
});
try {
  for (const phone of [false, true]) {
    const context = await browser.createBrowserContext();
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    const viewport = phone
      ? {width: 393, height: 852, isMobile: true, hasTouch: true}
      : {width: 1392, height: 960};
    await page.setViewport(viewport);
    await page.setBypassServiceWorker(true);
    await installUiTargets(page);
    await page.evaluateOnNewDocument(() => {
      Object.defineProperty(navigator, 'gpu', {value: undefined});
      addEventListener('beforeinstallprompt', e => e.stopImmediatePropagation(), true);
      localStorage.setItem('hookecho-settings', JSON.stringify({
        setup_done: true, seeded_workspaces: true, default_site: 'KTLX',
        mute_alerts: true,
        markers: [{id: 'home', name: 'Home', lat: 35.47, lon: -97.51, home: true}],
      }));
    });
    await page.setRequestInterception(true);
    const pointRequests = [];
    const historyRequests = [];
    page.on('request', request => {
      const url = new URL(request.url());
      if (/hrrr|rtma|gfs/i.test(url.href) && url.pathname.endsWith('.idx')) historyRequests.push(url.href);
      if (url.href.includes('api.weather.gov/points/')) pointRequests.push(url.href);
      if (/^https?:$/.test(url.protocol) && (url.origin !== base.origin || url.pathname.startsWith('/proxy/'))) {
        // Keep each lookup observable. A 503 otherwise starts a 30s per-provider cooldown.
        return request.respond({status: 503, headers: {'retry-after': '0'}, body: 'Weather service offline'});
      }
      return request.continue();
    });
    const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
    const visible = async name => {
      const p = await targetPoint(page, name);
      assert(p.x > 0 && p.x < viewport.width && p.y > 0 && p.y < viewport.height,
        name + ' must be inside the viewport');
      return p;
    };
    const click = async name => {
      await visible(name);
      await wait(400); // Allow the drawer slide and first egui layout pass to settle.
      const {x, y} = await visible(name);
      if (phone && name === "Close") assert.equal(await page.evaluate((x, y) => document.elementFromPoint(x, y)?.id, x, y),
        'hookecho', name + ' must receive the tap');
      if (phone) await page.touchscreen.tap(x, y);
      else await page.mouse.click(x, y, {delay: 60});
      // A subpage can discard its first egui layout pass on navigation.
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
    };
    const openForecastTools = async mode => {
      if (phone) {
        await click('More tools');
        await click('Forecast tools');
        await visible('Local forecast');
        return;
      }
      await visible('Forecast tools');
      const targets = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
      const [button] = targets['Forecast tools'];
      const [tools] = targets['Edit top bar'];
      assert(button.x + button.w <= tools.x && Math.abs(button.y-tools.y)<2 && button.y >= 44 && button.y < 110,
        mode + ' keeps Forecast pinned on the Clearline toolbar');
      await click('Forecast tools');
      await visible('Local forecast');
    };
    const toolsClosed = () => page.waitForFunction(launcher => {
      const targets = globalThis.__hookechoUiTargets.controls;
      return targets[launcher] && !targets['Local forecast'];
    }, {timeout: 5000}, phone ? 'More tools' : 'Forecast tools');
    await page.goto(base.href, {waitUntil: 'domcontentloaded'});
    if (phone) await click('More tools');
    await click('Places');
    await click('Forecast for Home');
    for (const tab of ['Today', 'Hourly', 'Week', 'Plan']) await click('Forecast ' + tab);
    await click('Close forecast');
    assert.deepEqual(historyRequests, [], 'A collapsed history chart must not download model grids');
    await openForecastTools('Radar');
    await click(phone ? 'Close' : 'Forecast tools');
    await toolsClosed();
    if (phone) await click('More tools');
    await click(phone ? 'Controls' : 'Map controls');
    await visible('Close controls');
    if (phone) await click('Close controls');
    await openForecastTools(phone ? 'Radar after Controls' : 'Radar with Controls open');
    assert.equal(await page.evaluate(() => Boolean(globalThis.__hookechoUiTargets.controls['Close controls'])), false);
    for (const name of ['Hazard outlooks', 'Storm trends', 'Atmospheric profile',
      'Ensembles & AI', 'Storm environment', 'Forecast briefing']) await visible(name);
    if (phone) {
      await wait(400);
      const top = await visible('Close');
      const bottom = await visible('Forecast briefing');
      const controls = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
      assert.equal(controls['Forecast briefing'][0].h, controls['Local forecast'][0].h,
        'the final forecast row should fit without clipping');
      // On a phone the sheet replaces the dock instead of sharing space with it.
      assert(!controls['More tools'] && !controls['3D view'], 'The map controls must yield to the forecast drawer');
      assert(top.y > 0 && bottom.y + controls['Forecast briefing'][0].h / 2 <= viewport.height,
        'Briefing and close button fit the viewport');
      // Rotate with the menu open. Even in the short drawer the first action
      // should be fully tappable without scrolling past the caption.
      await page.setViewport({...viewport, width: 844, height: 390});
      await page.waitForFunction(() => {
        const c = globalThis.__hookechoUiTargets.controls;
        return c.Close?.[0].y < 390 && c['Local forecast']?.[0].w > 393;
      });
      // The anchored area uses its previous measured height on the resize pass.
      // Sample the settled drawer after the orientation change.
      await page.evaluate(() => new Promise(resolve =>
        requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const landscape = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
      const first = landscape['Local forecast'][0];
      assert(first.h >= 44 && first.y >= 0 && first.y + first.h <= 390,
        'landscape must leave room for the first forecast action');
      await page.setViewport(viewport);
      await visible('Forecast briefing');
    }
    // Drawer navigation and data-source controls stay usable even if none
    // of the external feeds respond. Tabs must fit inside the phone drawer.
    await click('Hazard outlooks');
    for (const tab of ['Winter', 'Fire', 'Tropical']) await click(tab);
    await visible('64 kt');
    await click('Flood');
    await click('Day 2');
    await visible('Refresh outlook');
    const hazards = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
    const back = hazards['All forecast tools'][0];
    for (const label of ['Choose radar station', 'Adjust station gate filter', 'Retry radar', 'Use nearby radar']) {
      for (const item of hazards[label] ?? []) {
        assert(item.y + item.h <= back.y || item.x >= back.x + back.w,
          `${label} must leave the forecast back button accessible during an outage`);
      }
    }
    await click('All forecast tools');
    await click('Storm trends');
    await visible('Refresh storm trends');
    await click('All forecast tools');
    await click('Atmospheric profile');
    await visible('Next forecast hour');
    const dock = 'Chart position and width';
    if (phone) {
      assert(!(await page.evaluate(name => !!globalThis.__hookechoUiTargets.controls[name], dock)));
    } else {
      const choose = async option => {
        await click(dock);
        await click(option);
        if (await page.evaluate(() => !!globalThis.__hookechoUiTargets.controls['Dock left'])) {
          await page.keyboard.press('Escape');
        }
        await wait(400);
      };
      const initial = await visible(dock);
      await choose('Compact');
      const compact = await visible(dock);
      assert(compact.x < initial.x, 'Compact should shrink the sounding drawer');
      await choose('Wide');
      assert((await visible(dock)).x > initial.x, 'Wide should enlarge the sounding drawer');
      await choose('Dock right');
      const right = await visible(dock);
      assert(right.x > viewport.width - 200, 'Dock right should move the sounding controls');
      await click('Expand analysis workspace');
      await visible('Next forecast hour');
      await click('Expand analysis workspace');
      await wait(400);
      assert.deepEqual(await visible(dock), right, 'Restore should retain the right dock');
      await click('Close');
      await openForecastTools('Radar');
      await click('Atmospheric profile');
      await wait(400);
      assert.deepEqual(await visible(dock), right, 'Reopening should retain the session dock');
    }
    await click('Close');
    await openForecastTools('Radar');
    await click('Ensembles & AI');
    await visible('Open case');
    if (!phone) assert((await visible(dock)).x < viewport.width - 200, 'Dock settings are per tool');
    await click('Close');
    await openForecastTools('Radar');
    const livePoint = () => page.waitForRequest(r => r.url().includes('api.weather.gov/points/'), {timeout: 10000});
    await Promise.all([livePoint(), click('Forecast briefing')]);
    if (!phone) await visible(dock);
    await click('Day 3');
    await click('Close');
    await openForecastTools('Radar');
    await click('Storm environment');
    await toolsClosed();
    await visible('Expand pane 4');
    // The four maps should open in the approved order even when the
    // upstream requests fail. Loading four radar products would look similar.
    await page.waitForFunction(() => {
      if (!location.hash.startsWith('#scene=')) return false;
      const scene = JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/')));
      const {panes, link_cameras} = scene.workspace;
      return link_cameras && panes.length === 4 && panes.every(pane => !pane.show_radar)
        && panes[0].fields_on.includes('analysis.rtma.dewpoint-2m')
        && panes[1].fields_on.includes('model.mesoscale.cape')
        && panes[2].fields_on.includes('model.mesoscale.srh')
        && panes[3].fields_on.includes('satellite.goes.abi.c13');
    }, {timeout: 15000});
    // This offline fixture forces every grid request to fail. On a phone,
    // the four-second, tap-to-dismiss error messages occupy the drawer lane.
    if (phone) await wait(4800);
    await openForecastTools('Analysis');
    await click('Restore radar panes');
    await toolsClosed();
    await visible('Expand pane 4');
    if (phone) {
      await click('Choose panes');
      await click('Single pane');
    } else await click('Local radar');
    await visible('Choose radar product');
    if (phone) await click('More tools');
    await click(phone ? 'National' : 'National Overview');
    const timeline = phone
      ? await visible('National radar timeline')
      : await (await page.waitForSelector('input[aria-label="National timeline"]', {visible:true})).boundingBox();
    await wait(400);
    const title = await visible('Collapse national controls');
    const source = await visible('Live radar');
    assert(title.y + 32 < source.y, 'The source switch must clear the title');
    const compare = await visible('Compare forecast with radar');
    const toolbar = await visible(phone ? 'More tools' : 'Edit top bar');
    if (phone) {
      assert(timeline.y < compare.y && compare.y + 20 < toolbar.y, 'Compare must clear the bottom toolbar');
    } else {
      assert(toolbar.y + 20 < compare.y && compare.y < source.y,
        'Compare belongs between the top toolbar and playback');
      assert(timeline.y > source.y && timeline.y + timeline.height <= viewport.height,
        'The National timeline must fit below the model buttons');
    }
    await click('Earlier frame');
    await visible('Later frame');
    // Portrait fit puts the map center north of the forecast area. There
    // should be no point request until the user selects a U.S. location.
    // Desktop fit is in the U.S. and must fetch the archive during history.
    const previousPoints = pointRequests.length;
    await Promise.all([
      !phone && page.waitForRequest(r => r.url().includes('outlook_progression.py'), {timeout: 10000}),
      click('Forecast briefing'),
    ]);
    await visible('Day 1');
    await click('Close');
    assert.equal(pointRequests.length, previousPoints, 'History must not request a live point forecast');
    await click('Live radar');
    await visible('Weather legend');
    await openForecastTools('National Overview');
    await click('Close');
    await toolsClosed();
    await visible('Compare forecast with radar');
    await Promise.all([
      phone ? page.waitForRequest(r => r.url().includes('day3otlk_cat.lyr.geojson'), {timeout: 10000}) : livePoint(),
      click('Forecast briefing'),
    ]);
    await visible('Day 1');
    await click('Close');
    if (phone) assert.equal(pointRequests.length, previousPoints, 'National outlook has no local forecast point');
    await visible('Compare forecast with radar');
    assert.deepEqual(errors, []);
    console.log('Forecast controls passed at ' + viewport.width + 'px');
    await context.close();
  }
} finally {
  await browser.close();
}
