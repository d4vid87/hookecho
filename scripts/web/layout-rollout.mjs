// Exercise the shipping toolbar and real pointer/keyboard input with a pre-upgrade profile.
import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { setTimeout as delay } from 'node:timers/promises';
import puppeteer from 'puppeteer';
import { fixtureRadar } from './fixtures/radar.mjs';
import { installUiTargets, clickTarget, targetPoint } from './fixtures/ui.mjs';

const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:44787/';
const out = process.env.HOOKECHO_LAYOUT_OUTPUT ?? 'outputs/layout-rollout';
await mkdir(out, { recursive: true });
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'],
});
try {
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  const point = (name) => targetPoint(page, name);
  // egui updates hit rectangles on the following pass, including after
  // resizing the viewport or changing the available undo/redo actions.
  const settle = () =>
    page.evaluate(
      () =>
        new Promise((resolve) =>
          requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(resolve))),
        ),
    );
  const click = async (name) => {
    await settle();
    await clickTarget(page, name);
  };
  const controls = () => page.evaluate(() => globalThis.__hookechoUiTargets.controls);
  const prefs = () => page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).radar_layout);
  const choose = async () => {
    await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Move Station']);
    await settle();
    await point('Edit top bar');
    await page.keyboard.press('t');
    await click('Saved layouts');
    await point('Use Midnight');
  };
  await page.setViewport({ width: 1468, height: 1150 });
  await installUiTargets(page);
  await page.setBypassServiceWorker(true);
  await page.evaluateOnNewDocument(() => {
    if (localStorage.getItem('hookecho-settings')) return;
    localStorage.setItem(
      'hookecho-settings',
      JSON.stringify({
        setup_done: true,
        default_site: 'KDMX',
        seeded_workspaces: true,
        mute_alerts: true,
        radar_feed: 'ArchiveOnly',
        radar_layout: {
          version: 1,
          active: 'Damaged',
          saved: {
            Midnight: { legend: { scale: 1.1, at: [0, 0.5] } },
            Damaged: { station: { at: 'bad' } },
          },
        },
      }),
    );
  });
  await fixtureRadar(page, {
    loopFrames: true,
    emptyOverlays: true,
    appOrigin: new URL(base).origin,
  });
  await page.goto(base + '#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z', {
    waitUntil: 'domcontentloaded',
  });
  await point('Scrub radar scans');
  const factory = await point('Radar color scale');
  assert(factory.x > 1300);
  assert(!(await controls())['Move Station']);
  await choose();
  assert(!(await controls())['Use layout Damaged']);
  await point('Use layout Midnight');
  await page.screenshot({ path: out + '/picker.png' });
  await click('Back to Customize');
  await click('Saved layouts');
  await click('Use layout Midnight');
  await page.waitForFunction(
    () => JSON.parse(localStorage.getItem('hookecho-settings')).radar_layout.active === 'Midnight',
  );
  await page.waitForFunction(() => globalThis.__hookechoUiTargets.controls['Radar color scale']?.[0].x < 80);
  assert((await point('Radar color scale')).x < 80);
  const legacy = (await prefs()).saved.Midnight;
  await choose();
  await click('Edit layout');
  await click('Enlarge control');
  await point('Undo');
  await click('Save as');
  await point('Layout name');
  await page.keyboard.type('Studio', { delay: 85 });
  await delay(450);
  await click('Use now');
  await click('Save layout');
  await page.waitForFunction(
    () => JSON.parse(localStorage.getItem('hookecho-settings')).radar_layout.saved.Studio,
  );
  const saved = await prefs();
  assert.equal(saved.active, 'Midnight');
  assert.deepEqual(saved.saved.Midnight, legacy);
  assert(saved.saved.Studio.station.scale > 1);
  await choose();
  await click('Use Midnight');
  await page.waitForFunction(
    () => JSON.parse(localStorage.getItem('hookecho-settings')).radar_layout.active === null,
  );
  assert.deepEqual((await prefs()).saved, saved.saved);
  await page.reload({ waitUntil: 'domcontentloaded' });
  await point('Choose radar product');
  await page.waitForFunction(
    () => globalThis.__hookechoUiTargets.controls['Radar color scale']?.[0].x > 1300,
  );
  assert.deepEqual(await point('Radar color scale'), factory);
  await page.setViewport({ width: 393, height: 852 });
  await point('Switch interface');
  assert(!(await controls())['Edit top bar']);
  await page.setViewport({ width: 820, height: 600 });
  await point('Edit top bar');
  await choose();
  await click('Back to Customize');
  await click('Cancel pins');
  // Move the running view to a high-density screen without reloading.
  await page.setViewport({ width: 1100, height: 760, deviceScaleFactor: 2 });
  await page.waitForFunction(() => {
    const canvas = document.getElementById('hookecho');
    return devicePixelRatio === 2 && canvas.width === innerWidth * devicePixelRatio;
  });
  await choose();
  await point('Use layout Studio');
  await page.keyboard.press('Escape');
  await settle();
  assert(!(await controls())['Use Midnight']);
  assert.equal((await prefs()).active, null);
  assert.deepEqual(errors, []);
  console.log(
    'Midnight fallback, legacy layouts, save without applying, restore, reload and high-DPI cancel passed.',
  );
} finally {
  await browser.close();
}
