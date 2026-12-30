import puppeteer from 'puppeteer';
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { installUiTargets, clickTarget, targetPoint } from './fixtures/ui.mjs';
import { fixtureRadar } from './fixtures/radar.mjs';

const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:44788/';
const out = process.env.HOOKECHO_LAYOUT_OUTPUT ?? 'outputs/layout-panes';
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
    process.env.HOOKECHO_SMALL ? { width: 820, height: 600 } : { width: 1468, height: 1150 },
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
  const scene = () =>
    page.evaluate(() => JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))));
  const expectLinks = (cameras, times) =>
    page.waitForFunction(
      (cameras, times) => {
        if (!location.hash.startsWith('#scene=')) return false;
        const { workspace } = JSON.parse(
          atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/')),
        );
        return (
          workspace.panes.length === 2 && workspace.link_cameras === cameras && workspace.link_times === times
        );
      },
      { timeout: 10000 },
      cameras,
      times,
    );
  const toggleLink = async (name) => {
    await click('Pane options');
    await click(name);
    if ((await controls())[name]) {
      await page.keyboard.press('Escape');
      await settle();
    }
  };
  const pane = async (i) => (await controls())['Analysis map ' + i][0];
  const edit = async () => {
    // After reload the canvas can expose its fallback editor before React
    // mounts. Only the React editor has the Map profile action below.
    await page.waitForSelector('[data-target="Edit top bar"]', { visible: true });
    await click('Edit top bar');
    await click('Map profile');
  };
  const drag = async (name, dx, dy) => {
    const { x, y } = await point(name);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx, y + dy, { steps: 8 });
    await settle();
    await page.mouse.up();
    await settle();
  };
  await click('Dual Pane');
  await point('Analysis map 2');
  // Wait for the requested replay, so loading the first volume isn't
  // misreported as a scan change caused by a layout edit.
  if (process.env.HOOKECHO_DALLAS) {
    await page.waitForFunction(
      () => {
        if (!location.hash.startsWith('#scene=')) return false;
        const sources = JSON.parse(
          atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/')),
        ).radar_sources;
        return sources?.length === 2 && sources.every((s) => s?.object?.startsWith('KFWS20191021_'));
      },
      { timeout: 60000 },
    );
  }
  await capture('dual');
  await click('Pane options');
  await click('Edit splits and charts');
  await point('Resize split 1');
  await capture('split');
  const before = await scene();
  const first = await pane(1);
  await drag('Resize split 1', Math.round(first.w * 0.3), 0);
  await capture('after-drag');
  assert(Math.abs((await pane(1)).w / first.w - 1.3) < 0.02);
  await click('Equal');
  assert.deepEqual(await pane(1), first);
  await page.keyboard.down('Alt');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.up('Alt');
  await settle();
  assert(Math.abs((await pane(1)).w / first.w - 1.02) < 0.005, 'Keyboard adjustment moves 1% of the grid');
  await click('Undo');
  assert.deepEqual(await pane(1), first);
  await click('65/35');
  assert(Math.abs((await pane(1)).w / first.w - 1.3) < 0.02);
  await click('Swap');
  await click('Side scale');
  await click('Undo');
  await click('Redo');
  await click('Done');
  await point('Layout name');
  await wait(240);
  await page.keyboard.type('Dallas');
  await click('Save layout');
  await capture('saved');
  const second = await pane(2);
  assert(second.w > first.w);
  assert(second.x < (await pane(1)).x);
  const after = await scene();
  assert.deepEqual(after.workspace.panes, before.workspace.panes);
  assert.deepEqual(after.radar_sources, before.radar_sources);
  assert(after.workspace.link_cameras && after.workspace.link_times);
  await click('Expand pane 2');
  await point('Restore analysis grid');
  await click('Restore analysis grid');
  assert.deepEqual(await pane(2), second);
  // Switching back to the current workspace must restore the grid without
  // resynchronizing independent timelines or cameras.
  await toggleLink('Link cameras');
  await expectLinks(false, true);
  await toggleLink('Link times');
  await expectLinks(false, false);
  await click('Expand pane 2');
  await point('Restore analysis grid');
  await click('Dual Pane');
  await point('Expand pane 2');
  assert.deepEqual(await pane(2), second);
  await expectLinks(false, false);
  await toggleLink('Link cameras');
  await expectLinks(true, false);
  await toggleLink('Link times');
  await expectLinks(true, true);
  await click('Pin readings at next tap');
  await click('Analysis map 1');
  await point('Clear pinned readings');
  await edit();
  await click('Rows');
  assert((await pane(1)).y > second.y);
  await click('Cancel');
  assert.deepEqual(await pane(2), second);
  await edit();
  await click('Charts');
  await click('Add chart');
  await click('Chart source');
  await click('Bind chart to Pane 2');
  await click('Start on History');
  await click('Compact');
  await click('Move panel');
  await click('Bottom right');
  await capture('chart-editor');
  await click('Done');
  await point('Chart · History');
  await capture('history');
  const reading = async () =>
    Object.keys(await controls()).find((k) => k.startsWith('History pane 2 · Raw VEL · '));
  const compactReading = await reading();
  assert.match(compactReading, / kt$/);
  if (process.env.HOOKECHO_DALLAS) assert.match(compactReading, /[-.0-9]+ kt$/);
  await click('Focus chart');
  await capture('full');
  assert.equal(await reading(), compactReading);
  await click('Chart · Profile');
  await capture('profile');
  await click('Chart · Section');
  await capture('section');
  await click('Restore chart');
  await click('Chart · History');
  await click('Local radar');
  await point('Choose radar product');
  await point('Chart · History');
  assert(!(await controls())['Scrub echo history'], 'Missing pane must not use the active radar');
  assert(!(await reading()), 'Stale value from a missing pane');
  await click('Collapse charts');
  await point('Show charts');
  await click('Quad Pane');
  await point('Expand pane 4');
  await edit();
  await drag('Resize split 2', 0, -80);
  assert((await pane(1)).h < (await pane(2)).h);
  await capture('quad');
  const reset = (await controls()).Reset[0];
  assert(reset.x + reset.w <= page.viewport().width, 'Quad reset is clipped');
  await click('Cancel');
  await click('National Overview');
  await point('Fit U.S. to map');
  await edit();
  await click('Compact');
  await click('Move panel');
  await click('Top right');
  const grip = await point('Resize panel');
  await drag('Resize panel', -18, 24);
  assert((await point('Resize panel')).x < grip.x);
  await click('Undo');
  await capture('national-edit');
  await click('Done');
  await capture('national');
  const orig = await point('Focus National');
  assert(orig.x > page.viewport().width / 2);
  await click('Focus National');
  await capture('national-focus');
  await click('Restore National');
  await capture('national-restored');
  assert.deepEqual(orig, await point('Focus National'));
  await click('Dual Pane');
  await point('Analysis map 2');
  assert.deepEqual(await pane(2), second);
  await page.waitForFunction(
    () => JSON.parse(localStorage.getItem('hookecho-settings')).radar_layout?.saved.Dallas?.national,
  );
  const prefs = () => page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).radar_layout);
  const saved = (await prefs()).saved.Dallas;
  assert.deepEqual(saved.dual.order.slice(0, 2), [1, 0]);
  assert(saved.dual.vertical_scale.some(Boolean));
  assert.equal(saved.charts.pane, 1);
  assert.equal(saved.charts.tab, 'History');
  assert.equal(saved.quad, undefined, 'Cancel must leave the saved grid untouched');
  // Wait for the throttled share URL to reflect the switch back from National.
  await expectLinks(true, true);
  await page.reload({ waitUntil: 'domcontentloaded' });
  await point('Analysis map 2');
  await point('Chart · History');
  assert.deepEqual(await pane(2), second);
  await edit();
  await click('Saved layouts');
  await click('Use Midnight');
  await click('Done');
  assert.deepEqual(await pane(1), first);
  assert(!(await controls())['Chart · History']);
  await page.waitForFunction(
    () => JSON.parse(localStorage.getItem('hookecho-settings')).radar_layout?.active === null,
  );
  assert.deepEqual((await prefs()).saved.Dallas, saved);
  assert.deepEqual(errors, []);
  console.log('Phase 4 splits, pinned charts, focus, National and factory recovery passed');
}
try {
  await run();
} catch (e) {
  console.error(errors);
  await capture('failed');
  throw e;
} finally {
  await browser.close();
}
