// Phase 3. Use real egui hit targets, browser input and a recorded radar sweep.
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import { mkdir } from 'node:fs/promises';
import { installUiTargets, targetPoint, clickTarget } from './fixtures/ui.mjs';
import { fixtureRadar } from './fixtures/radar.mjs';

const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:44787/';
const archive = '#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z';
if (process.env.HOOKECHO_LAYOUT_OUTPUT) await mkdir(process.env.HOOKECHO_LAYOUT_OUTPUT, { recursive: true });
const browser = await puppeteer.launch({
  headless: true,
  executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'],
});
const page = await browser.newPage();
const errors = [];
page.on('pageerror', (e) => errors.push(e.message));
const point = (name) => targetPoint(page, name);
const click = (name) => clickTarget(page, name);
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const chord = async (mod, key) => {
  await page.keyboard.down(mod);
  await page.keyboard.press(key);
  await page.keyboard.up(mod);
  await wait(400);
};
// The modal is measured on its first frame. Use the settled hit targets,
// and let egui register the drag payload before releasing over the drop target.
const redraw = () => page.evaluate(() => new Promise(resolve =>
  requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
// A browser frame can finish before egui has consumed the pointer event.
// Wait for an actual UI pass after each phase of the gesture.
const pointerStep = async (send) => {
  const pass = await page.evaluate(() => globalThis.__hookechoUiTargets.pass);
  await send();
  await page.waitForFunction(previous => globalThis.__hookechoUiTargets.pass !== previous, {}, pass);
  await redraw();
};
const hover = async (source) => {
  // On a cold reload the first pass can be 28px below the final modal.
  // Hover until the target stops moving, then measure the drop after pickup.
  let from = await point(source);
  for (let i = 0; i < 5; i++) {
    await pointerStep(() => page.mouse.move(from.x, from.y));
    const next = await point(source);
    if (next.x === from.x && next.y === from.y) break;
    from = next;
    assert(i < 4, source + ' did not settle');
  }
  return from;
};
// Searching or opening the editor can move a row. Confirm the pin in
// the catalog before switching tabs, changing the search or saving.
const pin = async (name) => {
  const {x, y} = await hover('Pin tool ' + name);
  await page.mouse.click(x, y);
  await point('Unpin tool ' + name);
};
const drag = async (source, dest) => {
  const from = await hover(source);
  await pointerStep(() => page.mouse.down());
  await pointerStep(() => page.mouse.move(from.x + 12, from.y));
  await page.waitForFunction(() => document.querySelector('#hookecho').style.cursor === 'grabbing');
  const to = await point(dest);
  await pointerStep(() => page.mouse.move(to.x, to.y, { steps: 12 }));
  await page.mouse.up();
  await wait(500);
};
// A keyboard move or drop updates the list after the input pass. Compare both
// targets in the same rendered frame, even on software-rendered CI runners.
const expectPinAbove = (first, second) =>
  page.waitForFunction((first, second) => {
    const {controls} = globalThis.__hookechoUiTargets;
    return controls[first]?.[0]?.y < controls[second]?.[0]?.y;
  }, {timeout: 10000}, 'Select pin ' + first, 'Select pin ' + second);
const replace = async (name, value) => {
  await click(name);
  await chord('Control', 'a');
  await page.keyboard.type(value, { delay: 40 });
  if (name === 'Search tools') await page.keyboard.press('Enter');
  await wait(350);
};
const shot = async (name) => {
  if (process.env.HOOKECHO_LAYOUT_OUTPUT)
    await page.screenshot({ path: process.env.HOOKECHO_LAYOUT_OUTPUT + '/' + name + '.png' });
};
const saved = async () => page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).toolbar);
const absent = async (name) =>
  page.waitForFunction((name) => !globalThis.__hookechoUiTargets.controls[name], {}, name);
// A browser resize can leave the previous egui pass in the target table for
// a frame. Its scaled coordinates can land on Live or Warnings instead of Next.
async function resizeRadar(width, height) {
  await page.setViewport({ width, height });
  await page.waitForFunction(() => {
    const canvas = document.getElementById('hookecho');
    const edit = globalThis.__hookechoUiTargets.controls['Edit top bar']?.[0];
    return edit && canvas.width === innerWidth * devicePixelRatio &&
      Math.abs((edit.x + edit.w) * edit.scale - canvas.width) < 24;
  });
}
// Reloading a self-written #scene intentionally starts live. Keep the
// recorded sweep on its archive date while testing saved toolbar recovery.
async function reloadArchive() {
  await page.evaluate((hash) => history.replaceState(null, '', hash), archive);
  await page.reload({ waitUntil: 'domcontentloaded' });
  await page.waitForFunction(() => location.hash.startsWith('#scene=') &&
    JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))).radar_sources?.[0]?.object);
}
const open = async () => {
  await click('Edit top bar');
  await click('Tool library');
  await point('Save tools');
};
try {
  await page.setViewport({ width: 1468, height: 1150 });
  await installUiTargets(page);
  await page.setBypassServiceWorker(true);
  await page.evaluateOnNewDocument(() => {
    if (!localStorage.getItem('hookecho-settings')) {
      localStorage.setItem(
        'hookecho-settings',
        JSON.stringify({
          setup_done: true,
          default_site: 'KDMX',
          radar_feed: 'ArchiveOnly',
          seeded_workspaces: true,
          mute_alerts: true,
        }),
      );
    }
  });
  await fixtureRadar(page, { loopFrames: true, emptyOverlays: true, appOrigin: new URL(base).origin });
  await page.goto(base + archive, { waitUntil: 'domcontentloaded' });
  const originals = [
    'Layers',
    'MRMS mosaic',
    'SPC Outlook',
    'Places',
    'Map & colors',
    'Forecast tools',
    'Map controls',
    'Quick map tools',
    'Toggle Field mode',
    'Broadcast',
  ];
  await point('Edit top bar');
  for (const name of originals) await point(name);
  // Wait until the first scan replaces the provisional archive time.
  await page.waitForFunction(
    () =>
      location.hash.startsWith('#scene=') &&
      JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))).radar_sources?.[0]
        ?.object,
  );
  const scene = await page.evaluate(() => location.hash);
  await open();
  await shot('catalog');
  await click('New tool set');
  await replace('Tool set name', 'Storm desk');
  await replace('Tab name', 'Track');
  await pin('Layers');
  await pin('Forecast');
  await click('Select pin Forecast');
  await chord('Alt', 'ArrowUp');
  await expectPinAbove('Forecast', 'Layers');
  await replace('Search tools', 'radar opacity');
  await pin('Display');
  await shot('tools');
  await click('Add tab');
  await replace('Tab name', 'Inspect');
  await point('Edit tab Inspect');
  await replace('Search tools', 'product menu');
  await pin('Product menu');
  await click('Move tab left');
  await replace('Search tools', 'Rolling Fork');
  await point('Pin tool Rolling Fork, 2023');
  await shot('search');
  await click('Save tools');
  await point('Switch tool set');
  assert.equal(await page.evaluate(() => location.hash), scene);
  await click('Run Product menu');
  await point('Show velocity');
  await page.keyboard.press('Escape');
  await absent('Show velocity');
  await click('Switch tool set');
  await click('Use Storm desk / Track');
  await point('Run Display');
  await shot('ribbon');
  await click('Run Display');
  await point('Radar opacity');
  await click('Close controls');
  await page.waitForFunction(
    () => JSON.parse(localStorage.getItem('hookecho-settings')).toolbar?.library?.sets[0].active === 1,
  );
  const toolbar = await saved();
  assert.deepEqual(toolbar.library.sets[0].tabs[1].items, ['tool.Forecast', 'tool.Layers', 'menu.display']);
  await reloadArchive();
  await point('Run Display');
  await chord('Control', 'k');
  await drag('Select pin Forecast', 'Select pin Display');
  await expectPinAbove('Display', 'Forecast');
  await drag('Select pin Layers', 'Edit tab Inspect');
  await point('Select pin Product menu');
  await point('Select pin Layers');
  await click('Edit tab Track');
  await absent('Select pin Layers');
  await click('Clear tab');
  await click('Cancel tools');
  await absent('Cancel tools');
  await point('Run Display');
  assert.deepEqual(await saved(), toolbar);
  await open();
  await click('Clear tab');
  await click('Save tools');
  await point('Add tools');
  await click('Tools');
  for (const name of originals) await point(name);
  await page.keyboard.press('Escape');
  await absent('Broadcast');
  await click('Add tools');
  await pin('Places');
  await click('Save tools');
  await point('Places');
  await click('Switch tool set');
  await click('Use Midnight toolbar');
  await absent('Switch tool set');
  for (const name of originals) await point(name);
  await page.waitForFunction(
    () => JSON.parse(localStorage.getItem('hookecho-settings')).toolbar?.library?.active === null,
  );
  assert.deepEqual((await saved()).library.sets[0].tabs[1].items, ['tool.Places']);
  // Copy all ten standard shortcuts, add a nested action and make sure a
  // narrower window can reach both ends of the row without editing it.
  await open();
  await click('Copy tool set');
  await replace('Tool set name', 'Night shift');
  await replace('Search tools', 'Velocity palette');
  await pin('Velocity palette');
  await replace('Search tools', 'field route');
  await pin('Route');
  await click('Save tools');
  await absent('Save tools');
  await resizeRadar(960, 720);
  await point('Next tool page');
  // Page clicks take effect on the next egui pass. Wait for a new
  // shortcut before advancing again, even on a busy software renderer.
  const remaining = [...originals, 'Run Velocity palette', 'Run Route'];
  for (let i = 0; i < 12; i++) {
    const visible = await page.waitForFunction((names) => {
      const controls = globalThis.__hookechoUiTargets.controls;
      const shown = names.filter((name) => controls[name]?.length);
      return shown.length ? shown : false;
    }, {}, remaining);
    const shown = await visible.jsonValue();
    await visible.dispose();
    assert.deepEqual(shown, remaining.splice(0, shown.length));
    // The last two shortcuts may straddle a page boundary.
    if (shown.includes('Run Velocity palette')) {
      await click('Run Velocity palette');
      await point('Close controls');
      // Check after the drawer requests focus on the next frame too.
      await wait(500);
      await point('Velocity palette: High contrast (velocity)');
      await shot('palette');
      await click('Close controls');
      await absent('Close controls');
    }
    if (!remaining.length) break;
    await click('Next tool page');
  }
  assert.deepEqual(remaining, []);
  await click('Run Route');
  await wait(500);
  await point('Add reference');
  await shot('route');
  await click('Close controls');
  await click('Switch tool set');
  await click('Use Storm desk / Track');
  await point('Places');
  await click('Switch tool set');
  await click('Use Midnight toolbar');
  await absent('Switch tool set');
  await resizeRadar(1468, 1150);
  for (const name of originals) await point(name);
  // Exercise OS handoffs from a saved tab without opening external sites,
  // requesting location permission, sharing a scene or writing a file.
  await page.evaluateOnNewDocument(() => {
    const settings = JSON.parse(localStorage.getItem('hookecho-settings'));
    const items = [
      'action.CopyViewLink', 'action.CopyLiveSceneLink', 'action.CopyExactSceneLink',
      'action.SaveDiagnostics', 'action.OpenInWindy', 'tool.Broadcast', 'menu.gps',
    ];
    settings.toolbar.library = {
      active: 0,
      sets: [{ name: 'External', active: 0, tabs: [{ name: 'Main', items }] }],
    };
    localStorage.setItem('hookecho-settings', JSON.stringify(settings));
    const calls = (globalThis.handoffs = { links: [], modes: [], gps: false });
    window.open = (url) => { calls.links.push(url); return null; };
    navigator.share = async ({ url }) => {
      const token = new URL(url).hash.slice(7).replaceAll('-', '+').replaceAll('_', '/');
      calls.modes.push(JSON.parse(atob(token)).time_mode);
    };
    HTMLAnchorElement.prototype.click = async function () {
      const data = await (await fetch(this.href)).json();
      calls.file = [this.download, data.schema];
    };
    navigator.geolocation.getCurrentPosition = () => { calls.gps = true; };
    navigator.geolocation.watchPosition = () => { calls.gps = true; return 1; };
  });
  await reloadArchive();
  for (const name of ['Copy link to this view', 'Share live view', 'Share this exact time',
    'Save diagnostics', 'Open this view in Windy']) await click('Run ' + name);
  await click('Broadcast');
  await click('Run Locate with GPS');
  await page.waitForFunction(() => globalThis.handoffs.gps && globalThis.handoffs.file);
  const calls = await page.evaluate(() => globalThis.handoffs);
  assert.deepEqual(calls.modes, ['exact', 'live', 'exact']);
  assert.deepEqual(calls.file, ['hookecho-diagnostics.json', 'hookecho.diagnostics/v2']);
  assert.equal(new URL(calls.links[0]).hostname, 'www.windy.com');
  assert.equal(calls.links[1], new URL('/broadcast/', base).href);
  assert.deepEqual(errors, []);
  console.log(
    'Tool sets, drag, keyboard, menus, paging, persistence, empty ribbon, recovery, Midnight and browser handoffs passed.',
  );
} catch (error) {
  await shot('tools-error');
  console.error(errors);
  throw error;
} finally {
  await browser.close();
}
