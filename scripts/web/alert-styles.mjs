// HOOKECHO_BASE_URL=http://127.0.0.1:4357/ SCREENSHOTS=/tmp/alerts node scripts/web/alert-styles.mjs [desk|phone]
import assert from 'node:assert/strict';
import {mkdir} from 'node:fs/promises';
import puppeteer from 'puppeteer';
import {fixtureRadar} from './fixtures/radar.mjs';
import {installUiTargets, targetPoint} from './fixtures/ui.mjs';

const base = new URL(process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:4357/');
base.hash = 'goto=KTLX,-97.51,35.47,6.35';
const styles = ['Keyline', 'Broadcast', 'Inlay', 'Index', 'Thread', 'Clock',
  'Corners', 'Spotlight', 'Chalk', 'Veil', 'Halo'];
const slider = 'Alert polygon fill opacity';
const fadeSlider = 'Alert polygon fade-out zoom';
const delay = ms => new Promise(done => setTimeout(done, ms));
const snapshotDir = process.env.SCREENSHOTS;
if (snapshotDir) await mkdir(snapshotDir, {recursive: true});

// Keep all three polygons in view even on a phone. None of these alerts go on the network.
const features = ['Tornado Warning', 'Tornado Watch', 'Wind Advisory'].map((event, i) => {
  const lon = -97.85 + i * 0.14, lat = 35.90 - i * 0.29;
  return {
    type: 'Feature',
    geometry: {type: 'Polygon', coordinates: [[[lon, lat], [lon + 0.27, lat + 0.04],
      [lon + 0.32, lat + 0.19], [lon + 0.05, lat + 0.15], [lon, lat]]]},
    properties: {id: 'urn:fixture:style-' + i, event, areaDesc: 'Fixture ' + i,
      sent: new Date(Date.now() - 60000).toISOString(),
      expires: new Date(Date.now() + (i + 1) * 1800000).toISOString(),
      status: 'Actual', urgency: 'Immediate', severity: 'Severe', certainty: 'Observed'},
  };
});

const browser = await puppeteer.launch({headless: true, executablePath: process.env.CHROME_BIN,
  args: ['--mute-audio', '--no-sandbox', '--disable-dev-shm-usage', '--enable-unsafe-swiftshader',
    '--use-gl=angle', '--use-angle=swiftshader']});
try {
  for (const tag of process.argv.length > 2 ? process.argv.slice(2) : ['desk', 'phone']) {
    const phone = tag === 'phone';
    const ctx = await browser.createBrowserContext();
    const page = await ctx.newPage();
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    page.on('console', msg => {
      if (/panicked at|unreachable executed/i.test(msg.text())) errors.push(msg.text().slice(0, 240));
    });
    await page.setViewport(phone ? {width: 393, height: 852, isMobile: true, hasTouch: true}
      : {width: 1392, height: 960});
    await page.setBypassServiceWorker(true);
    await installUiTargets(page);
    await page.evaluateOnNewDocument(() => {
      Object.defineProperty(navigator, 'gpu', {value: undefined});
      globalThis.__hookechoMapTraceEnabled = true;
      globalThis.testPane = () => location.hash.startsWith('#scene=')
        ? JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))).workspace.panes[0]
        : null;
      if (!localStorage.getItem('hookecho-settings')) {
        localStorage.setItem('hookecho-settings', JSON.stringify({setup_done: true,
          seeded_workspaces: true, default_site: 'KTLX', radar_workspace: true, ui_scale: 1, mute_alerts: true}));
      }
    });
    const counts = await fixtureRadar(page, {
      appOrigin: base.origin, emptyOverlays: true, networkState: {offline: true},
      alertsResponse: () => ({status: 200, contentType: 'application/geo+json',
        headers: {'Cache-Control': 'no-store'}, body: JSON.stringify({type: 'FeatureCollection', features})}),
    });
    const snapshot = async name => {
      if (snapshotDir) await page.screenshot({path: `${snapshotDir}/alerts-${tag}-${name}.png`});
    };
    // On software rendering, a fixed delay can end before the next layout pass.
    const afterPaint = () => page.evaluate(() => new Promise(resolve =>
      requestAnimationFrame(() => requestAnimationFrame(resolve))));
    const settledPoint = async name => {
      let point = await targetPoint(page, name);
      for (let sample = 0; sample < 12; sample++) {
        await afterPaint();
        const next = await targetPoint(page, name);
        if (Math.hypot(next.x - point.x, next.y - point.y) < 0.5) return next;
        point = next;
      }
      assert.fail(name + ' moved before input');
    };
    const click = async name => {
      const {x, y} = await settledPoint(name);
      if (phone) await page.touchscreen.tap(x, y);
      else await page.mouse.click(x, y, {delay: 75});
      await delay(200);
    };
    const drag = async (x, y, dx, dy) => {
      if (phone) await page.touchscreen.touchStart(x, y);
      else { await page.mouse.move(x, y); await delay(75); await page.mouse.down(); }
      await afterPaint();
      for (let i = 1; i <= 8; i++) {
        const point = [x + dx * i / 8, y + dy * i / 8];
        if (phone) await page.touchscreen.touchMove(...point);
        else await page.mouse.move(...point);
        await delay(40);
      }
      await afterPaint();
      if (phone) await page.touchscreen.touchEnd();
      else await page.mouse.up();
      await delay(350);
    };
    const choose = async style => {
      const name = 'Alert style: ' + style;
      // Scroll only the style gallery, using a visible card as the gesture origin.
      for (let i = 0; i < 6; i++) {
        const controls = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
        if (controls[name]?.[0].h >= 24) break;
        const lowest = Object.keys(controls).filter(key => key.startsWith('Alert style: '))
          .sort((a, b) => controls[b][0].y - controls[a][0].y)[0];
        if (!lowest) break;
        const {x, y} = await targetPoint(page, lowest);
        if (phone) await drag(x, y, 0, -120);
        else { await page.mouse.move(x, y); await page.mouse.wheel({deltaY: 120}); await delay(400); }
      }
      await click(name);
    };
    const open = async () => {
      if (phone) await click('More tools');
      await click('Map & colors');
      await click('Alert polygons');
      await settledPoint(slider);
      await settledPoint(fadeSlider);
    };
    const fadeZoom = () => page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).alert_fade_zoom);
    const changeZoom = async () => {
      const center = await settledPoint(fadeSlider);
      await drag(center.x, center.y, 8, 0);
      await page.waitForFunction(() => JSON.parse(localStorage.getItem('hookecho-settings')).alert_fade_zoom > 9);
      return fadeZoom();
    };
    const saved = async (style, pct) => {
      await page.waitForFunction((style, pct) => {
        const settings = JSON.parse(localStorage.getItem('hookecho-settings'));
        return settings.alert_style === style && settings.alert_opacity_pct === pct;
      }, {timeout: 10000}, style.toLowerCase(), pct);
    };
    try {
      await page.goto(base.href, {waitUntil: 'domcontentloaded'});
      await click('Open weather alerts');
      await targetPoint(page, 'Read Tornado Warning');
      await click('Watch');
      await targetPoint(page, 'Read Tornado Watch');
      await click('Advisory');
      await targetPoint(page, 'Read Wind Advisory');
      assert(counts.alertsRequests.length > 0);
      await click('Close alert panel');
      await open();
      await snapshot('default');
      const controls = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
      const fill = controls[slider][0], fade = controls[fadeSlider][0];
      const reset = controls['Reset alert appearance'][0], mapZoom = controls['Use current map zoom'][0];
      const done = controls['Close controls'][0];
      assert.equal(fill.x, fade.x, 'the two slider rails start together');
      assert.equal(fill.w, fade.w, 'the two slider rails have the same length');
      for (const button of [reset, mapZoom]) {
        assert(Math.abs(button.x + button.w - done.x - done.w) <= 1,
          'alert actions line up with the edge of the header');
      }
      // Saving an unrelated setting exposes the defaults without touching the alert controls.
      await click('Radar site marker');
      await click('Site marker: Diamond');
      await saved('Veil', 100);
      assert.equal(await fadeZoom(), 7.35);
      await click('Alert polygons');
      for (const style of styles) {
        await choose(style);
        await saved(style, 100);
        await snapshot(style.toLowerCase());
      }
      // Reopen from the top of the panel after browsing through the last card.
      await click('Close controls');
      await snapshot('map');
      await open();
      const {x, y} = await settledPoint(slider);
      // Move past the midpoint on both desktop and narrow phone rails.
      await drag(x, y, 15, 0);
      await page.waitForFunction(() => {
        const pct = JSON.parse(localStorage.getItem('hookecho-settings')).alert_opacity_pct;
        return Number.isInteger(pct) && pct > 50 && pct < 100;
      }, {timeout: 10000});
      const opacity = await page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).alert_opacity_pct);
      const custom = await changeZoom();
      await saved('Halo', opacity);
      await page.reload({waitUntil: 'domcontentloaded'});
      await open();
      await snapshot('restored');
      // Force the reloaded app to write its own settings. Reading the old storage
      // alone would pass even if the app silently reverted to the defaults.
      await click('Radar site marker');
      await click('Site marker: Focus');
      await page.waitForFunction(() => JSON.parse(localStorage.getItem('hookecho-settings')).site_marker === 'focus');
      await saved('Halo', opacity);
      assert.equal(await fadeZoom(), custom, 'custom cutoff persists across a reload');
      await click('Alert polygons');
      const restored = await settledPoint(slider);
      await drag(restored.x, restored.y, -130, 0);
      await saved('Halo', 0);
      await snapshot('halo-fill-0');
      await click('Reset alert appearance');
      await saved('Veil', 100);
      assert.equal(await fadeZoom(), 7.35);
      assert.equal(await page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).site_marker), 'focus');
      await snapshot('reset');
      // Compare the same polygons with the controls out of the way, especially on phones.
      await click('Close controls');
      await snapshot('veil-reset-100');
      for (const pct of [0, 100]) {
        await open();
        const center = await settledPoint(slider);
        await drag(center.x, center.y, pct === 0 ? -130 : 130, 0);
        await saved('Veil', pct);
        await snapshot(`veil-fill-${pct}-controls`);
        await click('Close controls');
        await snapshot(`veil-fill-${pct}`);
      }
      // Center on the warning. The offline fixture gives us a uniform basemap
      // to compare against a sample just outside the polygon at close zoom.
      // The desktop header and phone controls offset the map from the viewport center.
      const x0 = Math.floor(page.viewport().width / 2);
      const y0 = await page.evaluate(phone => {
        const canvas = document.getElementById('hookecho');
        const rect = canvas.getBoundingClientRect();
        const {scale} = globalThis.__hookechoUiTargets.controls['Open weather alerts'][0];
        const mapHeight = globalThis.__hookechoMapTrace.frames.findLast(frame => frame[1] === 0)[7];
        const half = mapHeight / 2 * scale * rect.height / canvas.height;
        // Midnight starts at the top edge. Sweep ends one margin above the bottom.
        return Math.floor(phone ? rect.top + half : rect.bottom - half - 8 * scale * rect.height / canvas.height);
      }, phone);
      const sample = (y = y0) => page.screenshot({clip: {x: x0 - 2, y: y - 2, width: 4, height: 4}, encoding: 'base64'});
      const atWarning = (site, zoom) => page.waitForFunction((site, zoom) => {
        const p = testPane();
        return p?.site === site && p.zoom === zoom && p.show_radar && p.fields_on.length === 0
          && Math.abs(p.lon + 97.69) < 0.0001 && Math.abs(p.lat - 35.995) < 0.0001;
      }, {timeout: 15000}, site, zoom);
      const zoomTo = async (site, zoom) => {
        await page.goto(new URL(`#goto=${site},-97.69,35.995,${zoom}`, base).href);
        await atWarning(site, zoom);
        await saved('Veil', 100);
        await snapshot(`zoom-${site}-${zoom}`);
      };
      await zoomTo('KTLX', 6.35);
      const full = await sample();
      await zoomTo('KTLX', 6.85);
      const partial = await sample();
      await zoomTo('KTLX', 7.35);
      const clear = await sample();
      assert.notEqual(full, clear);
      assert.notEqual(full, partial);
      assert.notEqual(partial, clear);
      // At this scale the label sits beside the warning. Sample bare map above it.
      assert.equal(clear, await sample(y0 - 48), 'close warning interior matches bare map');
      await open();
      await changeZoom();
      await click('Close controls');
      assert.equal(await sample(), full, 'raising the cutoff brings the fill back at the same map scale');
      await open();
      await click('Use current map zoom');
      await page.waitForFunction(() => JSON.parse(localStorage.getItem('hookecho-settings')).alert_fade_zoom === 7.35);
      await click('Close controls');
      assert.equal(await sample(), clear, 'Use map clears the fill without zooming or disabling the polygon');
      if (phone) await page.touchscreen.tap(x0, y0);
      else { await page.mouse.move(x0, y0); await delay(120); await page.mouse.click(x0, y0, {delay: 75}); }
      await targetPoint(page, 'Show on map');
      await click('Close alert panel');
      await zoomTo('KTLX', 9.5);
      assert.equal(await sample(), clear, 'further zoom leaves the warning transparent');
      await zoomTo('KTLX', 6.35);
      assert.equal(await sample(), full, 'zooming out restores the saved fill');
      await zoomTo('KDMX', 7.35);
      if (phone) await click('Station');
      await click('Use nearby radar');
      await atWarning('KTLX', 7.35);
      assert.deepEqual(errors, []);
      console.log(tag, 'all styles, opacity', opacity + '%, cutoff', custom, 'reload, reset, zoom fade, hit test and local radar passed');
    } catch (error) {
      await snapshot('failure').catch(() => {});
      console.error(tag, errors);
      throw error;
    } finally {
      await ctx.close();
    }
  }
} finally {
  await browser.close();
}
