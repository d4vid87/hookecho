import puppeteer from 'puppeteer';
import assert from 'node:assert/strict';
import { mkdir, writeFile, readFile } from 'node:fs/promises';
import { installUiTargets, clickTarget, targetPoint } from './fixtures/ui.mjs';
import { fixtureRadar } from './fixtures/radar.mjs';

const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:44787/';
const out = process.env.HOOKECHO_LAYOUT_OUTPUT ?? 'outputs/layout-pilot';
await mkdir(out, { recursive: true });
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_BIN,
  headless: true,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'],
});
const page = await browser.newPage();
const errors = [];
page.on('pageerror', (e) => errors.push(e.message));
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const settle = () =>
  page.evaluate(
    () =>
      new Promise((resolve) =>
        requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(resolve))),
      ),
  );
const click = async (name) => {
  await clickTarget(page, name);
  await settle();
};
const point = (name) => targetPoint(page, name);
const controls = () => page.evaluate(() => globalThis.__hookechoUiTargets.controls);
const capture = async (name) => {
  await wait(600);
  await settle();
  await page.screenshot({ path: out + '/' + name + '.png' });
  await writeFile(out + '/' + name + '.json', JSON.stringify(await controls(), null, 2));
};
async function run() {
  await page.setViewport(
    process.env.HOOKECHO_LAYOUT_CYCLES ? { width: 960, height: 720 } : { width: 1468, height: 1150 },
  );
  await installUiTargets(page);
  await page.setBypassServiceWorker(true);
  await page.evaluateOnNewDocument((dallas) => {
    globalThis.__hookechoMapTraceEnabled = true;
    if (!localStorage.getItem('hookecho-settings'))
      localStorage.setItem(
        'hookecho-settings',
        JSON.stringify({
          setup_done: true,
          default_site: dallas ? 'KFWS' : 'KDMX',
          ...(dallas ? {} : { radar_feed: 'ArchiveOnly' }),
          seeded_workspaces: true,
          mute_alerts: true,
        }),
      );
  }, Boolean(process.env.HOOKECHO_DALLAS));
  if (!process.env.HOOKECHO_DALLAS)
    await fixtureRadar(page, { loopFrames: true, emptyOverlays: true, appOrigin: new URL(base).origin });
  await page.goto(
    // Use an archive time for the recorded KDMX sweep. Feeding a 2022 scan
    // into Live eventually triggers legitimate stale-station failover.
    base +
      (process.env.HOOKECHO_DALLAS
        ? '#goto=KFWS,-96.85,32.85,9,2019-10-21T02:17:28Z'
        : '#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z'),
    { waitUntil: 'domcontentloaded' },
  );
  await point('Edit top bar');
  if (process.env.HOOKECHO_LAYOUT_CYCLES) {
    // Cycle the real dialogs with input events. Wait for each state, not a
    // fixed delay, and sample after a warmup so first-use listeners are counted.
    const cycles = Number(process.env.HOOKECHO_LAYOUT_CYCLES);
    assert(Number.isInteger(cycles) && cycles > 0);
    const clickNow = async (name) => {
      const { x, y } = await point(name);
      await page.mouse.click(x, y);
    };
    const cdp = await page.createCDPSession();
    const snapshot = async () => {
      // Expired requests may still own listeners until GC. Sample retained
      // listeners, and separately track the actual input surfaces.
      await cdp.send('HeapProfiler.collectGarbage');
      const input = {};
      for (const expression of ['window', 'document', "document.getElementById('hookecho')"]) {
        const {
          result: { objectId },
        } = await cdp.send('Runtime.evaluate', { expression });
        const { listeners } = await cdp.send('DOMDebugger.getEventListeners', { objectId, depth: 0 });
        input[expression] = listeners.map((listener) => listener.type).sort();
        await cdp.send('Runtime.releaseObject', { objectId });
      }
      const { Nodes, JSEventListeners } = await page.metrics();
      return { input, Nodes, JSEventListeners, canvases: await page.$$eval('canvas', (all) => all.length) };
    };
    let first;
    for (let i = 0; i <= cycles; i++) {
      await clickNow('Edit top bar');
      await clickNow('Map profile');
      await point('Move Station');
      await clickNow('Enlarge control');
      await settle();
      await clickNow('Restore Midnight');
      await settle();
      await clickNow('Done');
      await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Move Station']);
      await settle();
      if (i % 10 === 0 || i === cycles) {
        const current = await snapshot();
        first ??= current;
        console.log('Restore cycle', i, current.Nodes, current.JSEventListeners, current.canvases);
        // Whole-page counts also include requests and timer-driven background
        // work. The editor owns no DOM or listeners outside these surfaces.
        assert.deepEqual(current.input, first.input);
        assert.equal(current.canvases, first.canvases);
        assert(current.Nodes <= first.Nodes, 'Retained extra DOM nodes');
      }
    }
    await cdp.detach();
    assert.deepEqual(errors, []);
    assert((await point('Choose radar product')).y < 120);
    return;
  }
  await wait(2500);
  await capture('factory');
  const times = await page.evaluate(async () => {
    const samples = [];
    for (let i = 0; i < 50; i++) {
      const t = performance.now();
      await new Promise(requestAnimationFrame);
      samples.push(performance.now() - t);
    }
    return samples.sort((a, b) => a - b);
  });
  console.log(
    'Browser rAF interval ms (diagnostic only)',
    times[25],
    times[47],
    Object.keys(await controls()),
  );
  await click('Edit top bar');
  await point('Save pins');
  await capture('shortcuts');
  if (!process.env.HOOKECHO_LAYOUT_BASELINE) {
    const editRow = await point('Map profile');
    const firstRow = await point('Pin Layers');
    await click('Pin Layers');
    // Unpinned rows move to the bottom. MRMS should now occupy the first slot.
    assert.deepEqual(await point('Pin MRMS'), firstRow);
    assert(!(await controls())['Map profile']);
    await page.mouse.click(editRow.x, editRow.y);
    await settle();
    await point('Save pins');
    assert(!(await controls())['Move Station']);
  }
  await click('Cancel pins');
  await page.keyboard.press('t');
  await point('Save pins');
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => !document.querySelector('[data-target="Save pins"]') && !globalThis.__hookechoUiTargets.controls['Save pins']);
  assert(!(await controls())['Save pins']);
  if (process.env.HOOKECHO_DALLAS) {
    await page.waitForFunction(
      () =>
        location.hash.startsWith('#scene=') &&
        JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))).radar_sources?.[0]
          ?.object,
      { timeout: 45000 },
    );
  }
  async function scene() {
    const hash = new URL(page.url()).hash;
    if (!hash.startsWith('#scene=')) return null;
    const { workspace, time_mode, times, radar_sources } = JSON.parse(
      Buffer.from(hash.slice(7), 'base64url'),
    );
    return { panes: workspace.panes, time_mode, times, radar_sources };
  }
  const initial = await scene();
  if (process.env.HOOKECHO_DALLAS) {
    assert.match(initial.radar_sources[0].object, /KFWS20191021/);
    assert.equal(initial.time_mode, 'exact');
  }
  // The local KDMX fixture and the Dallas replay share Midnight's locked
  // geometry. Check it on every release, even without external radar access.
  if (!process.env.HOOKECHO_LAYOUT_BASELINE) {
    await point('Scrub radar scans');
    const factory = JSON.parse(
      await readFile(new URL('../../outputs/layout-baseline/factory.json', import.meta.url), 'utf8'),
    );
    assert.deepEqual(await controls(), factory, 'Midnight geometry has changed');
  }
  const stats = async (name) => {
    const sample = await page.evaluate(() => {
      const { costs = [], frames, dropped } = globalThis.__hookechoMapTrace;
      const pct = (numbers, p) => numbers.sort((a, b) => a - b)[Math.floor(numbers.length * p)];
      return {
        frames: frames.length,
        dropped,
        prepareMsP95: pct(
          frames.map((f) => f[15]),
          0.95,
        ),
        paneUiMsP95: pct(
          costs.map((f) => f[4]),
          0.95,
        ),
        browser: navigator.userAgent,
      };
    });
    console.log(name, sample);
    await writeFile(out + '/' + name + '.json', JSON.stringify(sample, null, 2));
  };
  await stats('baseline-timing');
  if (process.env.HOOKECHO_LAYOUT_BASELINE) {
    assert.deepEqual(errors, []);
    return;
  }
  const edit = async () => {
    await click('Edit top bar');
    await click('Map profile');
    await point('Move Station');
    await wait(550);
  };
  const drag = async (name, dx, dy) => {
    const { x, y } = await point(name);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await wait(200);
    await page.mouse.move(x + dx, y + dy, { steps: 8 });
    await wait(350);
    await page.mouse.up();
    await wait(600);
    await settle();
  };
  await edit();
  await capture('editor');
  await page.evaluate(() => {
    globalThis.__hookechoMapTrace = { version: 1, frames: [], dropped: 0 };
  });
  const origin = await point('Move Station');
  await page.keyboard.down('Alt');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.up('Alt');
  await wait(400);
  assert(Math.abs((await point('Move Station')).y - origin.y - 8) < 2);
  await click('Undo');
  assert.deepEqual(await point('Move Station'), origin);
  await drag('Move Station', 310, 186);
  const moved = await point('Move Station');
  console.log('Station', origin, moved);
  assert(Math.abs(moved.x - origin.x - 310) < 3 && Math.abs(moved.y - origin.y - 186) < 3);
  await click('Undo');
  assert.deepEqual(await point('Move Station'), origin);
  await click('Redo');
  assert.deepEqual(await point('Move Station'), moved);
  await drag('Resize Station', 77, 12);
  assert((await point('Move Station')).x > moved.x + 25);
  for (const [part, dock] of [
    ['Color scale', 'Left edge'],
    ['Warnings', 'Right edge'],
    ['Playback', 'Top center'],
  ]) {
    await click('Move ' + part);
    await click('Move to');
    await click(dock);
    await click('Enlarge control');
  }
  await capture('moved');
  assert((await point('Move Playback')).y < 220);
  assert((await point('Move Color scale')).x < 80);
  assert((await point('Move Warnings')).y > 350);
  if (initial) assert.deepEqual(await scene(), initial);
  const cameras = await page.evaluate(() => globalThis.__hookechoMapTrace.frames.map((f) => f.slice(3, 6)));
  assert(cameras.length && cameras.every((camera) => camera.every((n, i) => n === cameras[0][i])));
  await stats('edit-timing');
  await page.evaluate(() => {
    globalThis.__hookechoMapTrace = { version: 1, frames: [], dropped: 0 };
  });
  await click('Save as');
  await point('Layout name');
  await page.keyboard.type('Dallas', { delay: 80 });
  await wait(450);
  await click('Save layout');
  await capture('locked');
  assert(!(await controls())['Move Station']);
  const prefs = () => page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).radar_layout);
  await page.waitForFunction(
    () => JSON.parse(localStorage.getItem('hookecho-settings')).radar_layout?.active === 'Dallas',
  );
  const saved = await prefs();
  console.log(JSON.stringify(saved));
  for (const part of ['legend', 'station', 'warnings', 'playback'])
    assert(saved.saved.Dallas[part].scale > 1);
  if (initial) assert.deepEqual(await scene(), initial);
  const product = await point('Choose radar product');
  assert(product.y > 280);
  assert((await point('Loop speed')).y < 220);
  assert((await point('Open weather alerts')).y > 350);
  assert((await point('Radar color scale')).x < 80);
  await stats('locked-timing');
  await click('Toggle Field mode');
  await point('Close controls');
  await settle();
  assert((await point('Choose radar product')).y < 120);
  assert((await point('Loop speed')).y > 1000);
  await click('Toggle Field mode');
  await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Close controls']);
  await settle();
  assert.deepEqual(await point('Choose radar product'), product);
  if (process.env.HOOKECHO_DALLAS) {
    await click('Play radar loop');
    await point('Pause radar loop');
    await edit();
    await click('Move Warnings');
    await click('Shrink control');
    await point('Pause radar loop');
    await page.keyboard.press('Escape');
    await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Move Station']);
    await settle();
    await click('Pause radar loop');
    await point('Play radar loop');
    await click('Open weather alerts');
    await point('Close alert panel');
    await settle();
    await click('Close alert panel');
    await settle();
    assert.deepEqual(await point('Choose radar product'), product);
  }
  await page.reload({ waitUntil: 'domcontentloaded' });
  await point('Choose radar product');
  await wait(1800);
  assert.deepEqual(await point('Choose radar product'), product);
  await click('Choose radar product');
  await point('Show velocity');
  await capture('products');
  await page.keyboard.press('Escape');
  await wait(600);
  await settle();
  await edit();
  const switcher = await point('Saved layouts');
  await click('Reset item');
  assert(!(await controls())['Saved layouts']);
  await page.mouse.click(switcher.x, switcher.y);
  await settle();
  assert(!(await controls())['Use Midnight'], 'Dirty draft can be discarded by a profile switch');
  await page.setViewport({ width: 780, height: 590 });
  await point('Cancel layout edits');
  await settle();
  await page.setViewport({ width: 1468, height: 1150 });
  await point('Move Station');
  await settle();
  assert.deepEqual(await point('Move Station'), origin);
  await click('Undo');
  assert((await point('Move Station')).y > 300);
  await click('Restore Midnight');
  await click('Cancel');
  assert.deepEqual(await point('Choose radar product'), product);
  assert.deepEqual(await prefs(), saved);
  await edit();
  await click('Restore Midnight');
  await click('Done');
  await page.waitForFunction(
    () => JSON.parse(localStorage.getItem('hookecho-settings')).radar_layout?.active === null,
  );
  await capture('restored');
  assert.deepEqual((await prefs()).saved, saved.saved);
  assert((await point('Choose radar product')).y < 120);
  assert((await point('Loop speed')).y > 1000);
  assert((await point('Open weather alerts')).y < 65);
  assert((await point('Radar color scale')).x > 1350);
  // Select the saved layout again after a factory reset, then verify that
  // a bad position on disk is recoverable even on the next cold start.
  await edit();
  await click('Saved layouts');
  await click('Use layout Dallas');
  await click('Done');
  assert.deepEqual(await point('Choose radar product'), product);
  await page.evaluateOnNewDocument(() => {
    const key = 'hookecho-settings';
    const settings = JSON.parse(localStorage.getItem(key));
    settings.radar_layout.saved.Dallas.station.at[0] = -42;
    localStorage.setItem(key, JSON.stringify(settings));
  });
  await page.reload({ waitUntil: 'domcontentloaded' });
  assert((await point('Choose radar product')).y < 120);
  assert((await point('Loop speed')).y > 1000);
  await edit();
  await click('Cancel');
  assert.deepEqual(errors, []);
  console.log('Layout pilot OK');
}
try {
  await run();
} catch (error) {
  console.error(errors);
  await capture('failure');
  throw error;
} finally {
  await browser.close();
}
