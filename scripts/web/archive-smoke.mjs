// Run against a served web build. The radar fixture supplies six one-minute scans.
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import { fixtureRadar } from './fixtures/radar.mjs';
import { installUiTargets, targetPoint } from './fixtures/ui.mjs';

const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'],
});
try {
  for (const phone of [false, true]) {
    const page = await browser.newPage();
    await page.setViewport(
      phone ? { width: 393, height: 852, isMobile: true, hasTouch: true } : { width: 1320, height: 874 },
    );
    await installUiTargets(page);
    const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:8773/';
    await fixtureRadar(page, { loopFrames: true, emptyOverlays: true, appOrigin: new URL(base).origin });
    await page.evaluateOnNewDocument(() => {
      localStorage.setItem(
        'hookecho-settings',
        JSON.stringify({
          setup_done: true,
          default_site: 'KBHX',
          seeded_workspaces: true,
          radar_workspace: true,
          mute_alerts: true,
        }),
      );
    });
    const click = async (name) => {
      // A new phone sheet measures its content before anchoring to the bottom.
      await targetPoint(page, name);
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      const { x, y } = await targetPoint(page, name);
      if (phone) await page.touchscreen.tap(x, y);
      else await page.mouse.click(x, y);
    };
    const open = async () => {
      if (phone) await click('More tools');
      await click(phone ? 'Archive' : 'Archive scans');
      await targetPoint(page, 'Search storms');
      await targetPoint(page, 'Replay Rolling Fork, 2023');
      await targetPoint(page, 'Open station replay');
    };
    const checkTime = async (minute) =>
      page.waitForFunction(
        (minute) => {
          if (!location.hash.startsWith('#scene=')) return false;
          const encoded = location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/');
          const scene = JSON.parse(atob(encoded));
          return (
            scene.time_mode === 'exact' &&
            scene.workspace.panes[0].site === 'KTLX' &&
            scene.radar_sources?.[0]?.object?.includes('KTLX20130520_17' + minute)
          );
        },
        {},
        minute,
      );
    await page.goto(base + '#goto=KBHX,-125.156,39.929,8');
    await page.waitForFunction(() => !document.querySelector('#boot'));
    // Clearline reserves space for the date and count. Opening a
    // recording must not shift the adjacent Live or Warnings targets.
    const header = async mode => {
      await targetPoint(page, mode);
      const controls = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
      let right = 0;
      return [mode, 'Archive scans', 'Open weather alerts', 'Hide shortcuts'].map(name => {
        assert.equal(controls[name]?.length, 1, name);
        const [{x, y, w, h}] = controls[name];
        assert(x >= right && x + w <= page.viewport().width && y >= 0 && y + h <= 58,
          name + ' must fit in the header without overlap');
        assert(w >= 44 && h >= 44, name + ' must remain easy to tap');
        right = x + w;
        return [x, y, w, h];
      });
    };
    const initial = phone ? null : await header('Live mode');
    await open();
    await click('Search storms');
    await page.keyboard.type('Moore');
    // The bottom sheet re-anchors as the search reduces the list to two rows.
    await page.waitForFunction(() => {
      const controls = globalThis.__hookechoUiTargets.controls;
      return controls['Replay Bridge Creek–Moore, 1999'] && !controls['Replay Rolling Fork, 2023'];
    });
    await click('Replay Moore, 2013');
    await checkTime('05');
    if (!phone) assert.deepEqual(await header('Go live'), initial);
    await open();
    assert.ok((await targetPoint(page, 'Archive go live')).y > 0);
    if (!phone) {
      await click('Archive date');
      await page.keyboard.down('Control');
      await page.keyboard.press('a');
      await page.keyboard.up('Control');
      await page.keyboard.type('2013-05-20');
      await click('Archive time');
      await page.keyboard.down('Control');
      await page.keyboard.press('a');
      await page.keyboard.up('Control');
      await page.keyboard.type('17:01');
      await click('Open station replay');
      await checkTime('01');
      await click('Radar tilt');
      await page.waitForFunction(() => Object.keys(globalThis.__hookechoUiTargets.controls)
        .some(name => name.startsWith('Select elevation ')));
      await click('Close controls');
      await checkTime('01');
      // The station console and the footer share one playhead. Step in both
      // directions and verify the actual archived object, not just the button.
      await click('Station next scan');
      await checkTime('02');
      await click('Station previous scan');
      await checkTime('01');
      await click('Station play');
      await targetPoint(page, 'Pause radar loop');
      await click('Station pause');
      await targetPoint(page, 'Play radar loop');
      await click('Restart radar loop');
      await targetPoint(page, 'Pause radar loop');
      await click('Pause radar loop');
      await targetPoint(page, 'Station play');
      await click('Station replay date');
      await targetPoint(page, 'Search storms');
      await page.keyboard.press('Escape');
      await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Search storms']);
      const live = await targetPoint(page, 'Go live');
      assert.ok(live.y < 72, 'Live stays in the desktop header');
      await click('Go live');
      await targetPoint(page, 'Live mode');
      await page.waitForFunction(() => {
        if (!location.hash.startsWith('#scene=')) return false;
        const scene = JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/')));
        return scene.time_mode === 'live' && scene.workspace.panes[0].site === 'KTLX';
      });
    } else {
      await click('Archive go live');
    }
    await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Search storms']);
    if (!phone) {
      assert.deepEqual(await header('Live mode'), initial);
      await click('Open weather alerts');
      await targetPoint(page, 'Close alert panel');
      await click('Close alert panel');
    }
    await page.close();
    console.log(phone ? 'Midnight archive passed' : 'Inset archive passed');
  }
} finally {
  await browser.close();
}
