import puppeteer from 'puppeteer';
import { mkdir } from 'node:fs/promises';
import assert from 'node:assert/strict';
import { setTimeout as wait } from 'node:timers/promises';
import { installUiTargets, settledTarget, targetPoint } from './fixtures/ui.mjs';
import { fixtureRadar } from './fixtures/radar.mjs';

const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:44792/';
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'],
});
const page = await browser.newPage();
const errors = [];
page.on('pageerror', e => errors.push(e.message));
const point = name => targetPoint(page, name);
const viewport = (width, height) => page.setViewport({ width, height, isMobile:true, hasTouch:true });
const tap = async name => {
  const {x, y} = await settledTarget(page, name);
  const hit = await page.evaluate((name, x, y) => {
    const el = document.elementFromPoint(x, y);
    const target = document.querySelector('[data-target="' + CSS.escape(name) + '"]') ?? document.getElementById('hookecho');
    return target.contains(el) ? null : el?.outerHTML.slice(0, 160) ?? 'outside viewport';
  }, name, x, y);
  assert.equal(hit, null, name + ' intercepted at ' + x + ', ' + y + ' by ' + hit);
  await page.touchscreen.tap(x, y);
  await wait(500);
};
try {
  await viewport(393, 852);
  await installUiTargets(page);
  await page.setBypassServiceWorker(true);
  const desktop = {
    version: 1, active: 'Dallas',
    saved: { Dallas: {
      station: { at: [0.25, 0.75], scale: 1.25 }, legend: null, playback: null, warnings: null,
      dual: { rows: true, shares: [35,50,50], order: [1,0,2,3], vertical_scale: [true,false,false,false] },
    } },
  };
  await page.evaluateOnNewDocument(radar_layout => {
    if (!localStorage.getItem('hookecho-settings'))
      localStorage.setItem('hookecho-settings', JSON.stringify({
        setup_done:true, seeded_workspaces:true, default_site:'KDMX', mute_alerts:true,
        radar_feed:'ArchiveOnly', radar_layout,
      }));
  }, desktop);
  await fixtureRadar(page, {loopFrames:true, emptyOverlays:true, appOrigin:new URL(base).origin});
  await page.goto(base+'#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z', {waitUntil:'domcontentloaded'});
  assert((await point('More tools')).x > 200);
  await tap('More tools');
  await tap('Touch layout');
  await tap('Thumb side Left');
  await tap('Button size Large');
  await tap('Color scale Left');
  await tap('Playback Above product');
  await tap('Move Models up');
  await tap('Arrange More tools');
  await tap('Move Places up');
  await tap('Save placement');
  assert((await point('More tools')).x < 100);
  assert((await point('Models')).x < (await point('Layers')).x);
  await tap('More tools');
  assert((await point('Places')).x < (await point('Product')).x);
  await tap('Close sheet');
  await viewport(852,393);
  await wait(900);
  assert((await point('More tools')).x > 400);
  await viewport(393,852);
  await wait(900);
  assert((await point('More tools')).x < 100);
  await page.reload({waitUntil:'domcontentloaded'});
  assert((await point('More tools')).x < 100);
  await tap('More tools');
  await tap('Touch layout');
  await tap('Reset placement');
  const client = await page.createCDPSession();
  const save = await point('Save placement');
  await client.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [save] });
  await wait(20);
  await client.send('Input.dispatchTouchEvent', { type: 'touchCancel', touchPoints: [] });
  await wait(20);
  await tap('Cancel placement');
  assert((await point('More tools')).x < 100);
  for (const width of [600, 650, 768]) {
    await viewport(width,1024);
    await settledTarget(page, 'Edit top bar');
    assert(await page.evaluate(() => {
      const actions = document.querySelector('.rr-phone-edit').getBoundingClientRect();
      const views = document.querySelector('.rr-views').getBoundingClientRect();
      return actions.left >= views.right && actions.right <= innerWidth &&
        actions.top >= views.top && actions.bottom <= views.bottom &&
        [...document.querySelectorAll('.rr-bar')].every(el => actions.bottom <= el.getBoundingClientRect().top);
    }), 'tablet mic and layout controls stay clear of views and shortcuts at ' + width);
  }
  await tap('Edit top bar');
  await tap('Touch layout');
  await tap('Radar controls Touch dock');
  await tap('Save placement');
  assert((await point('More tools')).x > 400);
  await viewport(1024,768);
  await point('Edit top bar');
  await page.waitForFunction(() => JSON.parse(localStorage.getItem('hookecho-settings')).touch_layout?.slots[2].dock);
  const settings = await page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')));
  assert.deepEqual(settings.radar_layout, desktop);
  assert.equal(settings.colorway, 'Midnight');
  assert.equal(settings.phone_layout, 'Midnight');
  assert.equal(settings.touch_layout.slots[0].left, true);
  assert.equal(settings.touch_layout.slots[1].left, false);
  assert.equal(settings.touch_layout.slots[3].dock, false);
  assert.deepEqual(errors, []);
  console.log('Touch profiles, rotation, persistence, reset cancellation and tablet dock passed');
} catch(e) {
  if (process.env.HOOKECHO_LAYOUT_OUTPUT) {
    await mkdir(process.env.HOOKECHO_LAYOUT_OUTPUT, { recursive: true });
    await page.screenshot({path: process.env.HOOKECHO_LAYOUT_OUTPUT + '/touch-error.png'});
  }
  throw e;
} finally {
  await browser.close();
}
