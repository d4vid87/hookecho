// HOOKECHO_BASE_URL=http://127.0.0.1:4357/ INTERFACE_SHOTS=/tmp/gallery node scripts/web/interface-gallery.mjs [desktop|phone]
import assert from 'node:assert/strict';
import {mkdir} from 'node:fs/promises';
import puppeteer from 'puppeteer';
import {fixtureRadar} from './fixtures/radar.mjs';
import {installUiTargets, targetPoint} from './fixtures/ui.mjs';

const base = new URL(process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:4357/');
base.search = base.hash = '';
const shots = process.env.INTERFACE_SHOTS;
if (shots) await mkdir(shots, {recursive: true});
const layouts = ['Sweep', 'Almanac', 'Dispatch', 'Lookout', 'Pulse', 'Ascent', 'Prism', 'Original'];
const products = ['Reflectivity', 'Velocity', 'CorrelationCoefficient', 'DifferentialReflectivity'];

async function exercise(context, device) {
  const phone = device === 'phone';
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', e => errors.push(e.message));
  page.on('console', m => {
    if (/panicked at|unreachable executed/i.test(m.text())) errors.push(m.text().slice(0, 240));
  });
  await page.setViewport(phone ? {width: 393, height: 852, isMobile: true, hasTouch: true}
    : {width: 1392, height: 960});
  await page.setBypassServiceWorker(true);
  await installUiTargets(page);
  await page.evaluateOnNewDocument(() => {
    Object.defineProperty(navigator, 'gpu', {value: undefined});
    if (location.protocol === 'about:' || localStorage.getItem('hookecho-settings')) return;
    // Omit layout and colorway so this exercises the shipping defaults.
    localStorage.setItem('hookecho-settings', JSON.stringify({
      setup_done: true, seeded_workspaces: true, default_site: 'KDMX', mute_alerts: true,
      radar_feed: 'ArchiveOnly', radar_data_level: 'LevelII',
      markers: [{id: 'home', name: 'Home', lon: -93.65, lat: 41.60, home: true, alert_radius_mi: 20}],
    }));
  });
  // Historical KDMX sweep with synthetic listing times. Never depend on today's storm coverage.
  await fixtureRadar(page, {
    emptyOverlays: true, forecast: true, loopFrames: true, frameCount: 3, vector: true,
    vectorResponse: () => ({status: 200, contentType: 'application/json',
      body: JSON.stringify({tiles: [base.origin + '/vector-fixture/{z}/{x}/{y}.pbf']})}),
    warningArchiveResponse: () => ({status: 200, contentType: 'application/geo+json',
      body: JSON.stringify({type: 'FeatureCollection', features: []})}),
  });

  const settle = () => page.evaluate(() => new Promise(resolve =>
    requestAnimationFrame(() => requestAnimationFrame(resolve))));
  const visible = async name => {
    const {x, y} = await targetPoint(page, name); // Also rejects duplicate controls.
    assert(x > 0 && x < page.viewport().width && y > 0 && y < page.viewport().height,
      device + ': ' + name + ' outside viewport');
    return {x, y};
  };
  const click = async name => {
    // Allow a new egui modal to center after its initial sizing pass.
    await targetPoint(page, name);
    await settle();
    const {x, y} = await visible(name);
    if (phone) await page.touchscreen.tap(x, y);
    else await page.mouse.click(x, y, {delay: 55});
    await settle();
  };
  const hidden = name => page.waitForFunction(name => !globalThis.__hookechoUiTargets.controls[name], {}, name);
  const snapshot = async name => {
    if (shots) await page.screenshot({path: `${shots}/${device}-${name}.png`});
  };
  const persisted = async name => {
    await page.waitForFunction(layout => {
      const s = JSON.parse(localStorage.getItem('hookecho-settings'));
      return s?.setup_done && s.layout === layout && s.colorway === 'Signal' && s.default_site === 'KDMX';
    }, {}, name === 'Original' ? 'Harbor' : name);
  };
  const checkDesk = async name => {
    await hidden('Close interface gallery');
    await settle();
    for (const control of ['Switch interface', 'Map controls', 'Layers', 'Forecast tools',
      'Open weather alerts', '3D map', 'Dual panes', 'Four panes']) await visible(control);
    if (name === 'Original') await visible('Product REF');
    else if (name === 'Prism') await visible('Wipe comparison');
    else await visible('Choose radar product');
    if (name === 'Sweep') {
      await visible('Pin a reading');
      await hidden('Expand map');
    } else if (name !== 'Prism' && name !== 'Original') {
      await visible('Expand map');
    }
    if (name === 'Lookout') await visible('Add a place');
    if (name === 'Pulse') await visible('Scrub echo history');
    assert.deepEqual(errors, []);
    await snapshot(name);
  };
  const choose = async name => {
    await click('Switch interface');
    await visible('Close interface gallery');
    await settle();
    for (const option of layouts) await visible('Switch to ' + option);
    if (name === 'Almanac') await snapshot('gallery');
    await click('Switch to ' + name);
    await persisted(name);
    await checkDesk(name);
  };
  const linked = count => page.waitForFunction(expected => {
    if (!location.hash.startsWith('#scene=')) return false;
    const scene = JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/')));
    const w = scene.workspace;
    return w.link_times && w.link_cameras && scene.lock_source_frame && w.panes.length === expected.length
      && w.panes.every((p, i) => p.moment === expected[i] && p.show_radar && p.site === 'KDMX');
  }, {}, products.slice(0, count));
  const testWipe = async () => {
    await linked(4);
    await click('Wipe comparison');
    await linked(2);
    const divider = 'Drag product divider';
    const {x, y} = await visible(divider);
    if (phone) await page.touchscreen.touchStart(x, y);
    else { await page.mouse.move(x, y); await page.mouse.down(); }
    await settle();
    const distance = page.viewport().width * 0.12;
    for (let i = 1; i <= 4; i++) {
      const next = x + distance * i / 4;
      if (phone) await page.touchscreen.touchMove(next, y);
      else await page.mouse.move(next, y);
      await settle();
    }
    if (phone) await page.touchscreen.touchEnd();
    else await page.mouse.up();
    await settle();
    assert((await visible(divider)).x > x + distance / 2, 'Dragging must move the product divider');
    await snapshot('wipe');
    await click('Dual panes');
    await hidden(divider);
    await linked(2);
    await click('Four panes');
    await linked(4);
  };

  try {
    const url = new URL(base);
    url.hash = 'goto=KDMX,-93.72,41.73,8,2022-03-05T17:01:00Z';
    await page.goto(url.href, {waitUntil: 'domcontentloaded'});
    await page.waitForFunction(() => !document.getElementById('boot'), {timeout: 90000});
    await checkDesk('Sweep');
    if (!phone) {
      await page.focus('#hookecho');
      await page.keyboard.press('KeyI');
      await click('Close interface gallery');
      await hidden('Close interface gallery');
    }
    await click('Pin a reading');
    const {width, height} = page.viewport();
    if (phone) await page.touchscreen.tap(width * 0.43, height * 0.43);
    else {
      // Leave the floating control and let egui hit-test the radar before pressing.
      await page.mouse.move(width * 0.43, height * 0.43);
      await settle();
      await page.mouse.click(width * 0.43, height * 0.43, {delay: 70});
    }
    await visible('Clear pinned readings');
    for (const name of layouts.slice(1)) {
      await choose(name);
      if (name === 'Almanac') {
        await click('Expand map');
        await click('Show panel');
        await visible('Expand map');
      }
      if (['Pulse', 'Ascent', 'Prism'].includes(name)) await visible('Clear pinned readings');
      if (name === 'Prism') await testWipe();
    }
    // A fresh document must retain the Original layout without a setup or scene link.
    await page.goto('about:blank');
    await page.goto(base.href, {waitUntil: 'domcontentloaded'});
    await checkDesk('Original');
    await choose('Sweep');
    await click('Choose radar product');
    for (const product of ['Show rain intensity', 'Show particle similarity', 'Show drop shape']) {
      await visible(product);
    }
    await click('Show velocity');
    await page.waitForFunction(() => {
      if (!location.hash.startsWith('#scene=')) return false;
      const data = atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'));
      return JSON.parse(data).workspace.panes[0].moment === 'Velocity';
    });
    if (!phone) {
      await page.focus('#hookecho');
      for (const previous of ['Original', 'Sweep']) {
        await page.keyboard.down('Shift');
        await page.keyboard.press('KeyI');
        await page.keyboard.up('Shift');
        await persisted(previous);
        await checkDesk(previous);
      }
    }
    assert.deepEqual(errors, []);
    console.log('Passed interface gallery on ' + device);
  } catch (error) {
    console.error(device, errors, await page.evaluate(() => ({
      layout: JSON.parse(localStorage.getItem('hookecho-settings'))?.layout,
      visible: Object.keys(globalThis.__hookechoUiTargets?.controls ?? {}),
    })));
    await snapshot('failure');
    throw error;
  }
}

const browser = await puppeteer.launch({headless: true, executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--mute-audio', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader']});
try {
  for (const device of process.argv.length > 2 ? process.argv.slice(2) : ['desktop', 'phone']) {
    assert(['desktop', 'phone'].includes(device), 'Expected desktop or phone');
    const context = await browser.createBrowserContext();
    try { await exercise(context, device); }
    finally { await context.close(); }
  }
} finally {
  await browser.close();
}
