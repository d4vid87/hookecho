// Local --serve opens a desk. A static deployment offers a link to the desktop app.
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import {clickTarget, installUiTargets, targetPoint} from './fixtures/ui.mjs';
import {fixtureRadar} from './fixtures/radar.mjs';

const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:4399/';
const hosted = process.argv.includes('--hosted');
const browser = await puppeteer.launch({
  headless: true, executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'],
});
try {
  const radar = await browser.newPage();
  await radar.setViewport({width: 1280, height: 900});
  await installUiTargets(radar);
  await radar.evaluateOnNewDocument(hosted => {
    if (location.protocol === 'about:' || localStorage.getItem('hookecho-settings')) return;
    localStorage.setItem('hookecho-settings', JSON.stringify({
      layout: 'Sweep', colorway: 'Midnight', setup_done: true, seeded_workspaces: true,
      default_site: 'KFWS', radar_workspace: true, mute_alerts: true,
      // Test both the shipping defaults and a pre-Broadcast custom ribbon.
      toolbar: hosted ? undefined : {pins: ['Layers', 'Field', 'Places']},
    }));
  }, hosted);
  if (hosted) {
    await fixtureRadar(radar, {appOrigin: new URL(base).origin, networkState: {offline: true}});
    await radar.goto(base, {waitUntil: 'domcontentloaded'});
    await radar.waitForFunction(() => !!navigator.serviceWorker.controller, {timeout: 60000});
    for (const width of [1280, 960]) {
      await radar.setViewport({width, height: 900});
      if (width === 960) await clickTarget(radar, 'Tools');
      const field = await targetPoint(radar, 'Toggle Field mode');
      const broadcast = await targetPoint(radar, 'Broadcast');
      if (width === 1280) {
        const edit = await targetPoint(radar, 'Edit top bar');
        assert(field.y === broadcast.y && field.x < broadcast.x && broadcast.x < edit.x);
      } else {
        assert(field.x === broadcast.x && field.y < broadcast.y);
      }
      const [target] = await Promise.all([
        browser.waitForTarget(t => t.type() === 'page' && t.url() === new URL('/broadcast/', base).href,
          {timeout: 12000}),
        clickTarget(radar, 'Broadcast'),
      ]);
      const setup = await target.page();
      await setup.waitForSelector('main a[rel~="noreferrer"]');
      assert.equal(await setup.$eval('h1', el => el.textContent), 'Broadcast Mode');
      assert.equal(await setup.$eval('main a', el => el.href), 'http://127.0.0.1:4388/');
      assert.equal(await setup.evaluate(() => window.opener), null);
      await setup.close();
      await radar.bringToFront();
      await targetPoint(radar, 'Local radar');
    }
    console.log('Default and overflow Broadcast buttons open the hosted setup separately from radar.');
  } else {
    await radar.goto(base + '#goto=KFWS,-96.85,32.85,9,2019-10-21T02:17:28Z', {waitUntil: 'domcontentloaded'});
    const field = await targetPoint(radar, 'Toggle Field mode');
    const broadcast = await targetPoint(radar, 'Broadcast');
    const places = await targetPoint(radar, 'Places');
    assert(field.x < broadcast.x && broadcast.x < places.x && field.y === broadcast.y);
    const scan = () => radar.evaluate(() => {
      if (!location.hash.startsWith('#scene=')) return null;
      const scene = JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/')));
      return [scene.workspace.panes[0].site, scene.time_mode, scene.radar_sources?.[0]?.object];
    });
    await radar.waitForFunction(() => location.hash.startsWith('#scene=') &&
      JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))).radar_sources?.[0]?.object,
    {timeout: 60000});
    const original = await scan();
    assert.deepEqual(original.slice(0, 2), ['KFWS', 'exact']);
    await radar.waitForFunction(() => !!navigator.serviceWorker.controller, {timeout: 60000});
    const [deskTarget] = await Promise.all([
      browser.waitForTarget(t => t.type() === 'page' && t.url().startsWith('http://127.0.0.1:') &&
        new URL(t.url()).origin !== new URL(base).origin, {timeout: 12000}),
      clickTarget(radar, 'Broadcast'),
    ]);
    const desk = await deskTarget.page();
    await desk.waitForSelector('#take:enabled', {timeout: 70000});
    await desk.waitForSelector('[data-layout=presenter][aria-pressed=true].on');
    await desk.waitForSelector('#editDesk:enabled');
    assert.equal(await desk.$eval('#deskEditor', el => el.hidden), true);
    await desk.click('#editDesk');
    await desk.waitForSelector('#deskEditor:not([hidden])');
    await desk.click('#cancelDesk');
    assert.equal(await desk.$eval('#scenario', el => el.value), 'dallas');
    assert.equal(await desk.$eval('#arm', el => el.textContent), 'Arm output');
    assert.equal(await desk.evaluate(() => window.opener), null);
    const [mapTarget] = await Promise.all([
      browser.waitForTarget(t => t.type() === 'page' && t !== radar.target() &&
        t.url().startsWith(new URL(base).origin + '/#goto=KFWS,'), {timeout: 12000}),
      desk.click('#back-to-radar'),
    ]);
    const map = await mapTarget.page();
    await map.waitForSelector('canvas#hookecho');
    assert.equal(await map.evaluate(() => window.opener), null);
    await map.waitForFunction(() => {
      if (!location.hash.startsWith('#scene=')) return false;
      const scene = JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/')));
      return scene.workspace.panes[0].moment === 'Velocity' && scene.time_mode === 'exact' &&
        scene.radar_sources?.[0]?.object === 'KFWS20191021_021306_V06';
    }, {timeout: 60000});
    await map.close();
    await desk.bringToFront();
    assert.equal(await desk.$eval('#arm', el => el.textContent), 'Arm output');
    assert.equal(await desk.$$eval('#list .shot', shots => shots.length), 2);
    await desk.close();
    await radar.bringToFront();
    assert.deepEqual(await scan(), original);
    await clickTarget(radar, 'Toggle Field mode');
    await targetPoint(radar, 'Pick target');
    await clickTarget(radar, 'Toggle Field mode');
    await radar.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Close controls']);
    assert.deepEqual(await scan(), original);
    console.log('Broadcast opens a disarmed Dallas desk, preserving custom pins, the radar scan and Field mode.');
  }
} finally {
  await browser.close();
}
