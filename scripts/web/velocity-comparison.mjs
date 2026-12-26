// Real NOAA velocity gates/constants; fixture requests use synthetic listing times.
import puppeteer from 'puppeteer';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import {fixtureRadar} from './fixtures/radar.mjs';
import {installUiTargets, clickTarget, targetPoint} from './fixtures/ui.mjs';

const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:8765/';
const output = process.env.HOOKECHO_VELOCITY_OUTPUT ?? 'outputs/velocity-comparison';
await fs.mkdir(output, {recursive: true});
const browser = await puppeteer.launch({headless: true,
  executablePath: process.env.CHROME_BIN ?? puppeteer.executablePath(),
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader']});
const report = {checks: [], errors: [], limits: ['Historical NOAA sweep under synthetic listing times; software GPU; no live-feed or real-device latency claim.']};
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
const page = await browser.newPage();
async function clickProduct(name) {
  // The bottom-anchored dock moves as the new product's tools and status arrive.
  await page.evaluate(() => { delete globalThis.__lastRailLayout; });
  await page.waitForFunction(label => {
    const {pass, controls} = globalThis.__hookechoUiTargets;
    const rect = controls[label]?.[0];
    if (!rect) return false;
    const last = globalThis.__lastRailLayout;
    if (!last || rect.x !== last.x || rect.y !== last.y) {
      globalThis.__lastRailLayout = {pass, x: rect.x, y: rect.y};
      return false;
    }
    return pass >= last.pass + 2;
  }, {}, name);
  const {x, y} = await targetPoint(page, name);
  await page.mouse.move(x, y);
  // Let hover settle before pressing. Waiting for a software-rendered frame
  // with the mouse held down can turn a click into a long press.
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  const point = await targetPoint(page, name);
  await page.mouse.click(point.x, point.y, {delay: 70});
}
try {
  await page.setViewport({width: 1280, height: 900});
  await page.setBypassServiceWorker(true);
  await installUiTargets(page);
  await fixtureRadar(page, {fixturePath: new URL('../../crates/wxdata/tests/data/kfws-velocity-sweep.bin', import.meta.url),
    loopFrames: true, frameCount: 1, emptyOverlays: true, vector: true, vectorResponse: async () => ({status: 200,
      contentType: 'application/json', body: JSON.stringify({tiles: [base + 'vector-fixture/{z}/{x}/{y}.pbf']})})});
  page.on('pageerror', error => report.errors.push(error.message));
  await page.evaluateOnNewDocument(() => {
    Object.defineProperty(navigator, 'gpu', {value: undefined});
    localStorage.clear();
    localStorage.setItem('hookecho-settings', JSON.stringify({setup_done: true,
      seeded_workspaces: true, default_site: 'KFWS', radar_feed: 'ArchiveOnly', live_loop_frames: 1,
      radar_workspace: true, ui_scale: 1}));
    globalThis.__velocityJobs = [];
    globalThis.__velocityReports = [];
    const create = URL.createObjectURL.bind(URL);
    URL.createObjectURL = blob => {
      blob.text().then(text => { try {
        const value = JSON.parse(text);
        if (value.schema === 'hookecho.diagnostics/v2') globalThis.__velocityReports.push(value);
      } catch {} });
      return create(blob);
    };
    let bridge;
    Object.defineProperty(globalThis, '__decodeVolume', {configurable: true, get: () => bridge,
      set: value => { bridge = async (bytes, op) => {
        const start = performance.now();
        // The worker transfers/detaches its input buffer, so inspect and copy before awaiting it.
        const input = op === 'bin' && bytes[bytes.length - 11] === 1 ? bytes.slice() : null;
        const result = await value(bytes, op);
        // bin payload ends in (Moment, f32 latitude, f32 longitude, bool dealias, bool precision).
        if (input) globalThis.__velocityJobs.push({
          corrected: input[input.length - 2] === 1, elapsedMs: performance.now() - start,
          input, result: result.slice(),
        });
        return result;
      }; },
    });
  });
  await page.goto(base + '#goto=KFWS,-97.3,32.6,7', {waitUntil: 'domcontentloaded'});
  await page.waitForFunction(() => !document.getElementById('boot') && location.hash.startsWith('#scene='), {timeout: 90000});
  await page.evaluate(() => document.getElementById('dismiss-install')?.click());
  await wait(1500);
  const command = async text => {
    await clickTarget(page, 'Search places and tools');
    await targetPoint(page, 'Close menu');
    await page.waitForFunction(() => document.activeElement?.tagName === 'INPUT');
    await page.keyboard.type(text);
    await targetPoint(page, `Details for ${text}`);
    await page.keyboard.press('Enter');
  };
  await page.evaluate(async () => {
    const url = performance.getEntriesByType('resource').find(entry =>
      /\/dist\/hookecho-[a-f0-9]+\.js$/.test(new URL(entry.name).pathname))?.name;
    const {radar_trace} = await import(url);
    globalThis.lastVelocityPaint = () => {
      const events = JSON.parse(radar_trace());
      const paint = events.findLast(event => event.stage === 'paint_recorded' && event.details.pane === 0);
      return events.find(event => event.stage === 'upload_requested'
        && event.details.token === paint?.details.token)?.details;
    };
  });
  await page.waitForFunction(() => lastVelocityPaint()?.moment === 'Reflectivity', {timeout: 30000});
  const initial = await page.evaluate(() => lastVelocityPaint());
  await targetPoint(page, 'Rain intensity');
  await targetPoint(page, 'Velocity');
  assert.equal(await page.evaluate(() =>
    Boolean(globalThis.__hookechoUiTargets.controls['Choose radar product'])), false,
  'the compact desktop rail replaces the duplicate product picker');
  const switchToVelocity = 'Velocity';
  for (const [width, height, expanded] of [[1280, 900, true], [1024, 900, false], [390, 844, false]]) {
    await page.setViewport({width, height});
    await wait(750);
    if (expanded) {
      await clickTarget(page, 'Full playback controls');
      await targetPoint(page, 'Choose radar product');
    }
    await page.waitForFunction(() => {
      const controls = globalThis.__hookechoUiTargets?.controls;
      const rain = controls?.['Rain intensity']?.[0];
      const velocity = controls?.Velocity?.[0];
      return rain && velocity && Math.abs(rain.x - velocity.x) < 2
        && Math.abs(rain.w - velocity.w) < 2 && velocity.y >= rain.y + rain.h;
    }, {timeout: 15000});
    const velocity = await targetPoint(page, switchToVelocity);
    assert(velocity.x < width && velocity.y < height, 'the lower Signal Rail button fits on-screen');
    if (expanded) {
      if (await page.evaluate(() => Boolean(globalThis.__hookechoUiTargets.controls.Play))) {
        await clickTarget(page, 'Play');
      }
      await targetPoint(page, 'Pause');
      const hint = 'Switching pauses the loop on the displayed scan.';
      const {x, y} = await targetPoint(page, switchToVelocity);
      await page.mouse.move(x, y);
      await targetPoint(page, hint);
      await page.mouse.move(width / 2, height / 2);
      const hintVisible = name => Boolean(globalThis.__hookechoUiTargets?.controls[name]?.length);
      await page.waitForFunction(name => !globalThis.__hookechoUiTargets?.controls[name]?.length, {}, hint);
      let focused = false;
      for (let tab = 0; tab < 40 && !focused; tab++) {
        await page.keyboard.press('Tab');
        await wait(100);
        focused = await page.evaluate(hintVisible, hint);
      }
      assert(focused, 'keyboard focus shows the same explanation as pointer hover');
      await page.keyboard.press('Enter');
    } else {
      await clickProduct(switchToVelocity);
    }
    await page.waitForFunction(() => lastVelocityPaint()?.moment === 'Velocity', {timeout: 30000});
    const switched = await page.evaluate(() => lastVelocityPaint());
    assert.equal(switched.site, initial.site);
    assert.equal(switched.object, initial.object, 'quick comparison must keep the drawn source volume');
    assert(switched.display_time, 'quick comparison must paint a time-stamped velocity cut');
    await page.waitForFunction(() =>
      JSON.parse(localStorage.getItem('hookecho.recovery.v1'))?.session?.workspace.panes[0].moment === 'Velocity');
    assert.equal(await page.evaluate(() =>
      JSON.parse(localStorage.getItem('hookecho.recovery.v1')).session.workspace.panes[0].srv), false,
      'the quick switch must show velocity relative to the radar site');
    if (expanded) {
      await targetPoint(page, 'Play');
      report.checks.push('Pointer hover and keyboard focus explain that switching pauses the displayed scan, and Enter pauses the active loop');
    }
    await clickProduct('Rain intensity');
    await page.waitForFunction(() => lastVelocityPaint()?.moment === 'Reflectivity', {timeout: 30000});
    assert.equal(await page.evaluate(() => lastVelocityPaint()?.object), initial.object);
    await page.waitForFunction(() => {
      const recovery = JSON.parse(localStorage.getItem('hookecho.recovery.v1'));
      const pane = recovery?.session?.panes?.[0];
      return pane && !pane.following && recovery.playing?.[0] === false;
    });
    if (expanded) await clickTarget(page, 'Minimal playback controls');
  }
  report.checks.push('Expanded, compact and phone Signal Rails show both products and switch on the same scan');
  await page.setViewport({width: 1280, height: 900});
  await targetPoint(page, 'Full playback controls');
  await command('Storm rotation (SRV)');
  await page.waitForFunction(() =>
    JSON.parse(localStorage.getItem('hookecho.recovery.v1'))?.session?.workspace.panes[0].srv === true
    && lastVelocityPaint()?.moment === 'Velocity');
  const relativeToken = await page.evaluate(() => lastVelocityPaint()?.token);
  await clickProduct('Velocity');
  await page.waitForFunction(token =>
    JSON.parse(localStorage.getItem('hookecho.recovery.v1'))?.session?.workspace.panes[0].srv === false
    && lastVelocityPaint()?.moment === 'Velocity' && lastVelocityPaint().token !== token, {}, relativeToken);
  assert.equal(await page.evaluate(() => lastVelocityPaint()?.object), initial.object);
  await clickProduct('Rain intensity');
  await page.waitForFunction(() => lastVelocityPaint()?.moment === 'Reflectivity');
  assert.equal(await page.evaluate(() => lastVelocityPaint()?.object), initial.object);
  report.checks.push('An explicitly selected storm-relative view can switch to base Velocity and Rain intensity on the same volume');
  await page.evaluate(() => { globalThis.__velocityJobs.length = 0; });
  const start = Date.now();
  await command('Compare raw / corrected velocity');
  await page.waitForFunction(() => {
    const session = JSON.parse(localStorage.getItem('hookecho.recovery.v1'))?.session;
    return session?.workspace.panes.length === 2
      && session.workspace.panes.every(pane => pane.moment === 'Velocity' && pane.site === 'KFWS')
      && session.workspace.panes[0].dealias_override === false
      && session.workspace.panes[1].dealias_override === true
      && session.panes.every(pane => !pane.following)
      && globalThis.__velocityJobs.some(job => job.corrected)
      && globalThis.__velocityJobs.some(job => !job.corrected);
  }, {timeout: 90000});
  report.readyMs = Date.now() - start;
  await wait(2000);
  await command('Save diagnostics');
  await page.waitForFunction(() => globalThis.__velocityReports.length > 0, {timeout: 15000});
  const diagnostics = await page.evaluate(() => globalThis.__velocityReports.at(-1));
  const panes = diagnostics.reproduction.panes;
  assert.equal(panes.length, 2);
  assert(panes.every(pane => pane.moment === 'Velocity' && pane.displayed_station === 'KFWS' && !pane.load_failed));
  assert.equal(panes[0].volume_time, panes[1].volume_time);
  assert(panes[0].volume_time);
  assert(diagnostics.render_metrics.panes.every(pane => pane.binned_bytes > 0
    && pane.radar_upload_requested > 0 && pane.radar_upload_requested === pane.radar_upload_prepared));
  report.checks.push('Both velocity panes upload actual radar at the same source station and volume time');
  report.worker = await page.evaluate(async () => {
    const raw = globalThis.__velocityJobs.find(job => !job.corrected);
    const corrected = globalThis.__velocityJobs.find(job => job.corrected);
    const sameSource = raw.input.length === corrected.input.length
      && raw.input.every((value, i) => i === raw.input.length - 2 || value === corrected.input[i]);
    const glue = performance.getEntriesByType('resource').find(entry => /\/dist\/hookecho-[a-f0-9]+\.js/.test(entry.name)).name;
    const wasm = await import(glue);
    const jobs = [raw, corrected].map(job => {
      const inline = wasm.bin_radar_display(job.input.slice());
      return {corrected: job.corrected, elapsedMs: job.elapsedMs, outputBytes: job.result.length,
        matchesInline: inline.length === job.result.length && inline.every((value, i) => value === job.result[i])};
    });
    const changedOutputBytes = raw.result.reduce((count, value, i) => count + (value !== corrected.result[i]), 0);
    return {sameSource, changedOutputBytes, jobs};
  });
  assert(report.worker.sameSource, 'the worker payloads must differ only in correction choice');
  assert(report.worker.jobs.every(job => job.matchesInline), 'Nyquist metadata must survive page/worker serialization');
  assert(report.worker.changedOutputBytes > 0, 'correction must actually change velocity gates in this fixture');
  report.checks.push('Raw/corrected jobs share identical sweep bytes and match inline output with real Nyquist metadata');
  await page.keyboard.press('Escape');
  await wait(500);
  const screenshot = await page.screenshot({path: `${output}/raw-corrected.png`});
  report.radarPixels = await page.evaluate(async base64 => {
    const bitmap = await createImageBitmap(new Blob([Uint8Array.from(atob(base64), c => c.charCodeAt(0))], {type: 'image/png'}));
    const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
    const ctx = canvas.getContext('2d'); ctx.drawImage(bitmap, 0, 0);
    // Exclude toolbar, playback and inspector. Count red/green velocity echoes in each map pane.
    return [[20, 120, 470, 620], [540, 120, 470, 620]].map(([x, y, width, height]) => {
      const {data} = ctx.getImageData(x, y, width, height); let count = 0;
      for (let i = 0; i < data.length; i += 4) if ((data[i] > 80 && data[i] > data[i + 1] * 1.5 && data[i] > data[i + 2] * 1.5)
        || (data[i + 1] > 80 && data[i + 1] > data[i] * 1.5 && data[i + 1] > data[i + 2] * 1.5)) count++;
      return count;
    });
  }, Buffer.from(screenshot).toString('base64'));
  assert(report.radarPixels.every(count => count > 1000), 'both maps must paint velocity coverage');
  report.checks.push('Both map panes paint visible velocity pixels; screenshot records processing labels');
  assert.deepEqual(report.errors, []);
} catch (error) {
  report.failureState = await page.evaluate(() => ({
    rail: ['Rain intensity', 'Velocity'].map(name => [name, globalThis.__hookechoUiTargets?.controls[name]]),
    recovery: JSON.parse(localStorage.getItem('hookecho.recovery.v1')),
    jobs: globalThis.__velocityJobs?.map(job => ({corrected: job.corrected,
      elapsedMs: job.elapsedMs, inputBytes: job.input.length, outputBytes: job.result.length})),
  }));
  await page.screenshot({path: `${output}/failure.png`});
  throw error;
} finally {
  await fs.writeFile(`${output}/report.json`, JSON.stringify(report, null, 2));
  await browser.close();
}
console.log(JSON.stringify(report));
