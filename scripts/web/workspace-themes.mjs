// Switch all colorways through the release controls. No internet or live scans required.
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import { installUiTargets, clickTarget } from './fixtures/ui.mjs';
import { fixtureRadar } from './fixtures/radar.mjs';

const themes = [
  ['Midnight', 'obsidian'], ['BlueHour', 'nocturne'], ['Dusk', 'dusk'],
  ['Porcelain', 'frost'], ['Graphite', 'graphite'], ['Tungsten', 'copper'],
  ['Glacier', 'tidal'], ['Electric', 'electric'], ['Mist', 'mist'],
  ['FrontPage', 'newsprint'], ['Ridge', 'ridge'], ['Orbit', 'orbit'],
];
const scene = page => JSON.parse(Buffer.from(new URL(page.url()).hash.slice(7), 'base64url'));

async function chooseTheme(page, index) {
  const trigger = 'button[aria-label="Choose theme"]';
  // The dock can replace the initial theme trigger as it mounts after reload.
  await page.locator(trigger).click();
  await page.waitForSelector('.rr-theme-picker[open]');
  const options = await page.$$('.rr-samples button');
  assert.equal(options.length, themes.length);
  await options[index].click();
  await page.waitForSelector('.rr-theme-picker[open]', {hidden:true});
}

const base = new URL(process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:4357/');
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'],
});
try {
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.setViewport({ width: 1468, height: 950 });
  await page.setBypassServiceWorker(true);
  await page.evaluateOnNewDocument(() => Object.defineProperty(navigator, 'gpu', { value: undefined }));
  await page.setRequestInterception(true);
  page.on('request', request => {
    const url = new URL(request.url());
    if (url.pathname === '/geo.json') return request.respond({ status: 200, body: 'null' });
    if (/^https?:$/.test(url.protocol) && (url.origin !== base.origin || url.pathname.startsWith('/proxy/')))
      return request.abort('internetdisconnected');
    return request.continue();
  });

  await page.goto(new URL('?setup', base).href, {waitUntil: 'domcontentloaded'});
  await page.waitForSelector('[data-target="Choose theme"]');
  await page.click('[data-target="Choose theme"]');
  await page.waitForSelector('.su-themes button');
  const buttons = await page.$$('.su-themes button');
  assert.equal(buttons.length, themes.length);
  assert.deepEqual(await page.$$eval('.su-themes [aria-pressed="true"]', buttons =>
    buttons.map(b => b.dataset.target)), ['Midnight']);
  const photos = new Set();
  for (const [index, b] of buttons.entries()) {
    await b.click();
    const [src, w] = await page.$eval('.su-monitor img', async image => {
      await image.decode();
      return [image.currentSrc, image.naturalWidth];
    });
    assert(w >= 900);
    assert(new URL(src).pathname.includes('/radar-preview-map' + themes[index][1] + '-'));
    photos.add(src);
  }
  assert.equal(photos.size, 12);
  await page.click('.su-compare');
  assert.equal(await page.$eval('.su-monitor img', img => img.src), [...photos][0]);
  await page.click('.su-compare');
  await page.click('[data-target="Choose location"]');
  await page.waitForSelector('[data-target="KFWS"]');
  await page.click('[data-target="KFWS"]');

  const check = async (index, tab = page, count = 1, site = 'KFWS') => {
    await tab.waitForFunction(([key, map], count, site) => {
      const settings = JSON.parse(localStorage.getItem('hookecho-settings'));
      const current = document.documentElement.dataset.colorway;
      if (!location.hash.startsWith('#scene=') || current !== key ||
          settings?.colorway !== key || settings.basemap !== map) return false;
      const scene = JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/')));
      return scene.workspace.panes.length === count &&
        scene.workspace.panes.every(p => p.basemap === map && p.site === site);
    }, {timeout:15000}, themes[index], count, site);
    const ground = await tab.evaluate(() => ({
      live: window.__hookechoTheme.ground,
      saved: JSON.parse(localStorage.getItem('hookecho-ui-ink')).ground,
    }));
    assert.equal(ground.live.slug, themes[index][1]);
    assert.deepEqual(ground.saved, ground.live);
    for (const key of ['label', 'halo', 'interstate', 'motorway', 'primary', 'secondary', 'stateLine', 'county'])
      assert.match(ground.live[key], /^#[0-9a-f]{6}(ff)?$/i);
    if (['ridge', 'orbit'].includes(ground.live.slug)) {
      assert.equal(ground.live.land, null);
      assert.equal(ground.live.water, null);
    } else {
      assert.match(ground.live.land, /^#[0-9a-f]{6}(ff)?$/i);
      assert.match(ground.live.water, /^#[0-9a-f]{6}(ff)?$/i);
    }
    const [bg, accent, bar] = await tab.evaluate(() => {
      const style = document.documentElement.style;
      return [style.getPropertyValue('--he-bg'), style.getPropertyValue('--he-accent'),
        document.querySelector('meta[name="theme-color"]').content];
    });
    if (index === 0) {
      assert.equal(bg, '', 'Midnight should clear other themes’ background overrides');
      assert.equal(accent, '');
      assert.equal(bar.toLowerCase(), '#000000');
    } else {
      assert(bg && accent && bg !== accent);
      assert.equal(bar, bg.slice(0, 7));
    }
    console.log('Verified', ...themes[index], site, count);
  };
  await check(11);
  await page.reload({waitUntil:'domcontentloaded'});
  await check(11);
  for (let i = 11; i >= 0; i--) {
    await chooseTheme(page, i);
    await check(i);
    const archive = await page.$eval('.rd-archive', async button => {
      await Promise.all(button.getAnimations().map(animation => animation.finished));
      return getComputedStyle(button).color;
    });
    const light = ['FrontPage', 'Porcelain'].includes(themes[i][0]);
    assert.equal(archive, light ? 'rgb(201, 24, 38)' : 'rgb(255, 69, 69)', themes[i][0]);
  }
  assert.equal(await page.evaluate(() => document.documentElement.dataset.colorway), 'Midnight');
  // In live mode the longer archive label must leave room for every action.
  for (const width of [451, 411, 401, 390, 375, 366, 365, 350, 340, 320, 1468]) {
    await page.setViewport({width, height:950});
    await page.waitForFunction(width => {
      const header = document.querySelector('.rd-workspace header');
      const actions = header?.querySelectorAll('.rd-actions button');
      return header?.clientWidth === width && actions.length === 4 &&
        [...actions].every(button => {
          const r = button.getBoundingClientRect();
          return r.width >= 30 && r.left >= 0 && r.right <= width &&
            button.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
        });
    }, {timeout:5000}, width);
  }
  // The linked replay below exercises the Full map dual-pane shortcut.
  await page.click('.rd-templates');
  await page.waitForSelector('.rt-full-map');
  await page.click('.rt-full-map');
  await page.waitForSelector('.rr-start');
  await page.close();

  // Switching maps must leave the linked replay, products, and camera intact.
  const linked = await browser.newPage();
  linked.on('pageerror', error => errors.push(error.message));
  await linked.setViewport({width:1468, height:950});
  await linked.setBypassServiceWorker(true);
  await linked.evaluateOnNewDocument(() => Object.defineProperty(navigator, 'gpu', {value:undefined}));
  await installUiTargets(linked);
  await fixtureRadar(linked, {loopFrames:true, emptyOverlays:true, appOrigin:base.origin});
  await linked.goto(new URL('#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z', base).href,
    {waitUntil:'domcontentloaded'});
  await linked.waitForFunction(() => location.hash.startsWith('#scene=') &&
    JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))).radar_sources?.[0]?.object);
  await clickTarget(linked, 'Dual Pane');
  await check(0, linked, 2, 'KDMX');
  const before = scene(linked);
  assert.equal(before.time_mode, 'exact');
  assert(before.workspace.link_cameras && before.workspace.link_times);
  await chooseTheme(linked, 3);
  await check(3, linked, 2, 'KDMX');
  const after = scene(linked);
  assert.deepEqual(after.workspace.panes, before.workspace.panes.map(p => ({...p, basemap:'frost'})));
  assert.deepEqual(after.times, before.times);
  assert(after.workspace.link_cameras && after.workspace.link_times);
  await clickTarget(linked, 'Local radar');
  await check(3, linked, 1, 'KDMX');
  await clickTarget(linked, 'Map & colors');
  await clickTarget(linked, 'Basemap');
  await clickTarget(linked, 'Basemap: Copper');
  await linked.waitForFunction(() => JSON.parse(localStorage.getItem('hookecho-settings')).basemap === 'copper');
  await linked.goto(base.href, {waitUntil:'domcontentloaded'});
  await linked.waitForFunction(() => location.hash.startsWith('#scene=') &&
    JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))).workspace.panes[0].basemap === 'copper');
  assert.equal(await linked.evaluate(() => document.documentElement.dataset.colorway), 'Porcelain');
  console.log('Manual basemap retained separately from the theme');
  assert.deepEqual(errors, []);
} finally { await browser.close(); }
