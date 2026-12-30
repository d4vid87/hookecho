// A failed download must not trap the live viewer on the newest scan.
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import {installSweepLoop} from './fixtures/sweep-loop.mjs';
import {installUiTargets, clickTarget, targetPoint} from './fixtures/ui.mjs';

const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:8765/';
const browser = await puppeteer.launch({executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader']});
async function livePage(setupDone, phone = false) {
  const context = await browser.createBrowserContext();
  const page = await context.newPage();
  await page.setViewport(phone ? {width: 393, height: 852, isMobile: true, hasTouch: true}
    : {width: 1392, height: 960});
  await page.setBypassServiceWorker(true);
  await installUiTargets(page);
  const errors = [];
  page.on('pageerror', e => errors.push(e.message));
  const loop = await installSweepLoop(page, base);
  await page.evaluateOnNewDocument(setup_done => {
    Object.defineProperty(navigator, 'gpu', {value: undefined});
    localStorage.setItem('hookecho-settings', JSON.stringify({setup_done,
      seeded_workspaces: true, default_site: 'KDMX', radar_feed: 'ArchiveOnly',
      radar_data_level: 'LevelII', live_loop_frames: 6, mute_alerts: true, overlays_on: []}));
  }, setupDone);
  return {context, page, errors, ...loop};
}

async function trackPaints(page, site) {
  await page.waitForFunction(() => !document.querySelector('#boot, #he-setup'), {timeout: 60000});
  await page.evaluate(async site => {
    const glue = performance.getEntriesByType('resource').find(entry =>
      /\/dist\/hookecho-[a-f0-9]+\.js$/.test(new URL(entry.name).pathname));
    const {radar_trace} = await import(glue.name);
    globalThis.drawnScans = () => {
      const events = JSON.parse(radar_trace());
      const uploads = new Map(events.filter(e => e.stage === 'upload_requested')
        .map(e => [e.details.token, e.object]));
      return events.filter(e => e.stage === 'paint_recorded' && e.details.pane === 0)
        .map(e => uploads.get(e.details.token)).filter(name => name?.startsWith(site))
        .map(name => /_(\d{6})_V\d{2}$/.exec(name)?.[1])
        .filter(Boolean).filter((time, i, all) => !i || all[i - 1] !== time);
    };
  }, site);
}

async function setupPlayback({layout, phone = false, linked = false, archive = false} = {}) {
  const {context, page, times, errors, networkState} = await livePage(false, phone);
  networkState.slowFrame = {time: times[2], delayMs: 1500};
  const path = linked ? '#goto=KFWS,-96.85,32.85,8,' + (archive ? '2022-03-05T23:20:24Z' : 'launch')
    : layout ? '?setup' : '';
  await page.goto(new URL(path, base).href, {waitUntil: 'domcontentloaded'});
  await page.waitForSelector('#su-layout');
  if (layout !== undefined) await page.select('#su-layout', layout);
  const selected = phone ? 'Midnight' : layout ?? 'station';
  assert.equal(await page.$eval('#su-layout', el => el.value), selected);
  for (const label of ['Choose theme', 'Choose location']) {
    const action = '[data-target="' + label + '"]';
    await page.waitForSelector(action);
    if (phone) await page.tap(action);
    else await page.click(action);
  }
  const station = linked ? '[data-target="Use linked location"]' : '[data-target=KFWS]';
  await page.waitForSelector(station);
  if (phone) await page.tap(station);
  else await page.click(station);
  const docked = !phone && !!selected;
  if (docked) await page.waitForSelector(`[data-mode="use"][data-template-id="${selected}"]`);
  const expectPaused = () => docked
    ? page.waitForSelector('.rd-transport button[title="Play loop"]', {visible: true})
    : targetPoint(page, 'Play radar loop');
  await trackPaints(page, 'KFWS');
  if (archive) {
    // A timestamp in the link takes precedence over automatic live playback.
    await page.waitForFunction(time => globalThis.drawnScans().at(-1) === time, {}, times[2]);
    await expectPaused();
    assert.equal(await page.evaluate(() => globalThis.drawnScans().at(-1)), times[2]);
  } else {
    // No Play click. The selected site's newest scan precedes a complete rolling loop.
    await page.waitForFunction(times => globalThis.drawnScans().join(',').includes(times.join(',')),
      {timeout: 45000}, [times.at(-1), ...times, times[0]]);
  }
  if (!layout && !archive) {
    if (docked) await page.click('.rd-transport button[title="Pause loop"]');
    else await clickTarget(page, 'Pause radar loop');
    await expectPaused();
    const paused = await page.evaluate(() => globalThis.drawnScans().at(-1));
    await new Promise(resolve => setTimeout(resolve, 1500));
    assert.equal(await page.evaluate(() => globalThis.drawnScans().at(-1)), paused);
    await expectPaused();
  }
  assert.deepEqual(errors, []);
  await context.close();
  console.log('KFWS setup passed', {layout: selected, linked, archive});
}

try {
  await setupPlayback();
  await setupPlayback({layout: 'focus'});
  await setupPlayback({phone: true});
  await setupPlayback({layout: 'compare'});
  await setupPlayback({linked: true, archive: true});
  await setupPlayback({layout: 'compare', linked: true});
  const {page, times, requests, networkState, errors} = await livePage(true);
  const missing = times[2];
  networkState.failFrame = missing;
  await page.goto(new URL('#goto=KDMX,-93.72,41.73,7', base).href, {waitUntil: 'domcontentloaded'});
  await trackPaints(page, 'KDMX');
  const available = times.filter(time => time !== missing);
  // No input. Wait for autoplay to paint a lap and wrap to the first scan.
  await page.waitForFunction(first => globalThis.drawnScans().filter(t => t === first).length >= 2,
    {timeout: 45000}, times[0]);
  const drawn = await page.evaluate(() => globalThis.drawnScans());
  assert(requests.aborted.some(url => url.includes(`_${missing}_`)));
  assert(!drawn.includes(missing));
  const start = drawn.indexOf(times[0]);
  assert.deepEqual(drawn.slice(start, start + available.length + 1), [...available, times[0]]);
  networkState.failFrame = null;
  await page.waitForFunction(times => globalThis.drawnScans().join(',').includes(times.join(',')),
    {timeout: 45000}, times);
  assert.equal(requests.volume, times.length, 'only the missing scan should retry');
  assert.deepEqual(errors, []);
  console.log('Autoplay drew all five available scans in order, then all six after recovery.');
} finally {
  await browser.close();
}
