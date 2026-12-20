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
  for (const scenario of ['desktop', 'touch phone', 'fresh station link', 'homepage', 'embed', 'bulletin']) {
    const phone = scenario === 'touch phone';
    const context = await browser.createBrowserContext();
    const page = await context.newPage();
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
    // Keep the starting view deterministic and exercise the tour even with feeds offline.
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
    const progress = i => i <= 2 ? `Radar tour ${i} of 2` : `Radar tour ${i - 2} of 6`;
    const step = index => visible(progress(index));
    const expectMap = async () => {
      await visible('Map controls');
      await settle();
      const names = await page.evaluate(() => Object.keys(globalThis.__hookechoUiTargets.controls));
      assert(!names.includes('Start tour') && !names.includes('Skip tour'), scenario + ': unexpected tour');
      assert.equal(await page.$eval('#radar-tour', el => el.textContent), '');
    };
    const expectSaved = () => page.waitForFunction(() =>
      JSON.parse(localStorage.getItem('hookecho-settings'))?.setup_done === true
        && !globalThis.__hookechoUiTargets.controls['Skip tour'], {timeout: 15000});
    const checkDefaultControls = async () => {
      // Start with the user's own toolbar after onboarding, without seeded settings.
      await click('Quick map tools');
      for (const tool of ['Pen', 'Circle', 'Arrow', 'Measure', 'Storm track', 'Identify']) {
        await visible(tool);
      }
      await click('Places');
      await visible('Business, U.S. address, city or ZIP code');
      await visible('Pin map center');
      await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Done drawing']);
      await click('Done');
      await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Pin map center']);
      await click('Map controls');
      await visible('Close controls');
      await settle();
      const [sites, location, frames, speed, colors, settings, tour] = await Promise.all([
        'Radar sites', 'Find a location', 'Frame count', 'Playback speed',
        'Choose map and radar colors', 'Settings', 'Replay radar tour',
      ].map(visible));
      assert(sites.x < location.x && sites.y < frames.y && frames.y < speed.y
        && speed.y < colors.y && colors.y < settings.y && settings.x < tour.x,
        scenario + ': expected location shortcuts, radar loop, display options and footer in Controls');
      const names = await page.evaluate(() => Object.keys(globalThis.__hookechoUiTargets.controls));
      assert(names.includes('Play loop in Controls') || names.includes('Pause loop in Controls'),
        scenario + ': playback should be available directly in Controls');
      await click('Close controls');
      await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Close controls']);
    };
    const replay = async () => {
      await click('Map controls');
      await click('Replay radar tour');
      await click('Start tour');
      await step(1);
    };

    if (scenario === 'embed' || scenario === 'bulletin') {
      const query = scenario === 'embed' ? '?embed' : '?bulletin=fixture';
      await page.goto(base.href + query, {waitUntil: 'domcontentloaded'});
      await expectMap();
    } else if (scenario === 'homepage') {
      // Follow the actual site links. Seeing the embedded map must not spend
      // the welcome before the visitor opens the app at their selected place.
      const place = {site: 'KFWS', lon: -96.9, lat: 32.8};
      const link = embed => {
        const {search, hash} = new URL(radarUrl(place, embed));
        return base.href + search + hash;
      };
      await page.goto(link(true), {waitUntil: 'domcontentloaded'});
      await expectMap();
      await page.goto(link(false), {waitUntil: 'domcontentloaded'});
      await visible('Start tour');
      await page.waitForFunction(({site, lon, lat}) => {
        if (!location.hash.startsWith('#scene=')) return false;
        const pane = JSON.parse(atob(location.hash.slice(7)
          .replaceAll('-', '+').replaceAll('_', '/'))).workspace.panes[0];
        return pane.site === site && Math.abs(pane.lon - lon) < 0.0001 && Math.abs(pane.lat - lat) < 0.0001;
      }, {timeout: 15000}, place);
      await click('Skip tour');
      await expectSaved();
      await page.goto('about:blank');
      await page.goto(link(false), {waitUntil: 'domcontentloaded'});
      await expectMap();
    } else if (scenario === 'fresh station link') {
      // Opening an ordinary station or scene must not silently complete the tour.
      await page.goto(base.href + '#goto=KTLX,-97.51,35.47,8', {waitUntil: 'domcontentloaded'});
      await page.waitForFunction(() => location.hash.startsWith('#scene=')
        && JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/')))
          .workspace.panes[0].site === 'KTLX', {timeout: 15000});
      await visible('Start tour');
      const scene = page.url();
      await page.goto('about:blank');
      await page.goto(scene, {waitUntil: 'domcontentloaded'});
      await visible('Start tour');
      await click('Skip tour');
      await expectSaved();
      await page.goto('about:blank');
      await page.goto(base.href, {waitUntil: 'domcontentloaded'});
      await expectMap();
    } else {
      await page.goto(base.href, {waitUntil: 'domcontentloaded'});
      await visible('Start tour');
      assert.match(await page.$eval('#radar-tour', el => el.textContent), /Bolt/);
      await page.evaluate(() => {
        window.open = url => { window.__tourLink = url; return null; };
      });
      await click('Star on GitHub');
      await visible('Skip tour');
      const [star, skip] = await page.evaluate(() => {
        const {controls} = globalThis.__hookechoUiTargets;
        return [controls['Star on GitHub'][0], controls['Skip tour'][0]];
      });
      assert(star.w >= 44 && star.h >= 44, scenario + ': GitHub button is too small to tap');
      assert(skip.x + skip.w <= star.x || star.x + star.w <= skip.x
        || skip.y + skip.h <= star.y || star.y + star.h <= skip.y,
        scenario + ': Skip tour overlaps the GitHub button');
      await page.waitForFunction(() => window.__tourLink);
      assert.equal(await page.evaluate(() => window.__tourLink), 'https://github.com/d4vid87/hookecho');
      await visible('Start tour');
      if (phone) {
        // Finish on a fresh profile, before a skip can set the completion flag.
        await click('Start tour');
        await step(1);
      } else {
        // The radar reads some input directly, outside the canvas widget tree.
        // Neither wheel nor drag on the dimmed map should change the camera.
        await page.waitForFunction(() => location.hash.startsWith('#scene='));
        const camera = () => page.evaluate(() => {
          const {lon, lat, zoom} = JSON.parse(atob(location.hash.slice(7)
            .replaceAll('-', '+').replaceAll('_', '/'))).workspace.panes[0];
          return {lon, lat, zoom};
        });
        const before = await camera();
        await page.mouse.move(120, 320);
        await page.mouse.wheel({deltaY: 200});
        await page.mouse.down();
        await page.mouse.move(200, 380, {steps: 5});
        await page.mouse.up();
        // The address bar updates at most once every 750 ms.
        await new Promise(resolve => setTimeout(resolve, 1100));
        assert.deepEqual(await camera(), before);
        await click('Skip tour');
        await expectSaved();
        await page.goto('about:blank');
        await page.goto(base.href, {waitUntil: 'domcontentloaded'});
        await expectMap();
        await replay();
      }
      await click('Back');
      await click('Start tour');
      await step(1);
      if (!phone) {
        await page.keyboard.press('ArrowRight');
        await step(1);
        await click('Practice 3:38');
        await page.keyboard.press('ArrowRight');
        await step(2);
        await page.keyboard.press('ArrowLeft');
        await step(1);
        await page.keyboard.press('Escape');
        await expectSaved();
        await expectMap();
        await click('Map controls');
        await click('Continue tour');
        await step(1);
      }
      const practice = ['3:38', 'Read warning', '10 mi', 'Velocity', 'Norman', '4 PM', 'Norman', 'High contrast'];
      const feedback = [/east of Moore/, /Moore was inside/, /Newcastle is inside/, /toward or away/,
        /79°F/, /10%/, /26 dBZ/, /bold bands/];
      let next;
      for (let i = 1; i <= 8; i++) {
        await step(i);
        await settle();
        const before = await page.$eval('#radar-tour', el => el.textContent);
        assert(before.startsWith(progress(i)));
        if (i === 1) {
          await click('Practice Play');
          await visible('Practice Pause');
          // Let the example advance past the initial frame, even with reduced motion.
          await new Promise(resolve => setTimeout(resolve, 1250));
          await click('Practice Pause');
          await visible('Practice Play');
          await page.waitForFunction(() => /At 3:33|east of Moore/.test(document.getElementById('radar-tour').textContent));
        }
        await click(`Practice ${practice[i - 1]}`);
        await page.waitForFunction(pattern => new RegExp(pattern).test(
          document.getElementById('radar-tour').textContent), {timeout: 15000}, feedback[i - 1].source);
        await step(i);
        await visible('Save & exit');
        await visible(i === 2 ? 'Go to my map' : 'Back');
        const name = i === 8 ? 'Finish' : i === 2 ? 'More lessons' : 'Next';
        const point = await visible(name);
        next ??= point;
        if (i !== 2) assert(Math.hypot(point.x - next.x, point.y - next.y) < 2, scenario + ': navigation moved at ' + i);
        await click(name);
      }
      await expectSaved();
      await expectMap();
      await checkDefaultControls();
      await page.goto('about:blank');
      await page.goto(base.href, {waitUntil: 'domcontentloaded'});
      await expectMap();
      await checkDefaultControls();
      if (phone) {
        await replay();
        await click('Save & exit');
        await expectSaved();
      } else {
        // The preview link works for a returning visitor, too.
        await page.goto(base.href + '?tour', {waitUntil: 'domcontentloaded'});
        await visible('Start tour');
      }
    }
    assert.deepEqual(errors, [], scenario);
    await context.close();
    console.log('Passed radar tour on ' + scenario);
  }
} finally {
  await browser.close();
}
