// Real worker round-trips and fallback rendering, using the committed radar fixture.
// HOOKECHO_MRMS_FIXTURE supplies a gzip MRMS GRIB2 object. For performance
// tests HOOKECHO_LEVEL2_FIXTURE can replace the default sweep with a whole
// modern Archive II file. Set HOOKECHO_BENCH=1 to collect draw timings.
import puppeteer from 'puppeteer';
import fs from 'node:fs/promises';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {fixtureRadar} from './fixtures/radar.mjs';
import {clickTarget, installUiTargets} from './fixtures/ui.mjs';

// HOOKECHO_QUAD=1 requires a full Level II fixture with all four moments.
// The committed single sweep lacks velocity.
const checkQuad = process.env.HOOKECHO_QUAD === '1';
if (checkQuad) assert(process.env.HOOKECHO_LEVEL2_FIXTURE, 'Supply a full HOOKECHO_LEVEL2_FIXTURE for Quad');

const output = process.env.HOOKECHO_PIPELINE_OUTPUT ?? 'outputs/radar-pipeline';
const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:8766/';
await fs.mkdir(output, {recursive: true});
const browser = await puppeteer.launch({headless: true,
  executablePath: process.env.CHROME_BIN ?? puppeteer.executablePath(),
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader']});
const report = {errors: [], checks: {}, jobs: [], limits: ['Fixture/protocol checks, not live-feed or physical-device speed claims.']};
// Compare the same KDMX display job on different builds. Avoid timing
// assertions here: browsers, CPU throttling and worker scheduling all vary.
async function renderedScan(page, site) {
  await page.waitForFunction(async site => {
    const glue = performance.getEntriesByType('resource').find(e => /\/dist\/hookecho-[a-f0-9]+\.js/.test(e.name)).name;
    const wasm = await import(glue);
    const events = JSON.parse(wasm.radar_trace());
    const requested = events.find(e => e.stage === 'upload_requested' && e.details.site === site);
    return requested && ['gpu_prepared', 'paint_recorded'].every(stage =>
      events.some(e => e.stage === stage && e.details.token === requested.details.token));
  }, {timeout: 15000}, site);
}
try {
  const page = await browser.newPage();
  await page.setViewport({width: 1200, height: 900});
  await page.setBypassServiceWorker(true);
  if (checkQuad) await installUiTargets(page);
  // Keep the recorded scan inside the live viewer’s freshness window.
  const scan = await fs.readFile(process.env.HOOKECHO_LEVEL2_FIXTURE ??
    new URL('../../crates/wxdata/tests/data/kdmx-one-sweep.bin', import.meta.url));
  const site = scan.toString('ascii', 20, 24);
  assert.match(site, /^[A-Z0-9]{4}$/, 'expected an Archive II volume header');
  report.level2Fixture = {site, inputBytes: scan.length, inputSha256: createHash('sha256').update(scan).digest('hex')};
  const slot = new Date((scan.readUInt32BE(12) - 1) * 86400000 + scan.readUInt32BE(16));
  const time = slot.toISOString().slice(11, 19).replaceAll(':', '');
  await page.evaluateOnNewDocument(epoch => {
    const OriginalDate = Date;
    const offset = epoch - OriginalDate.now();
    globalThis.Date = class extends OriginalDate {
      static now() { return OriginalDate.now() + offset; }
      constructor(...args) { super(...(args.length ? args : [OriginalDate.now() + offset])); }
    };
  }, slot.getTime() + 360000);
  await fixtureRadar(page, {recordedVolumes: {[time]: scan}, recordedDates: {[time]: slot.toISOString().slice(0, 10)},
    vector: true, emptyOverlays: true, vectorResponse: async () => ({
    status: 200, contentType: 'application/json', headers: {'Access-Control-Allow-Origin': '*'},
    body: JSON.stringify({tiles: [`${new URL(base).origin}/vector-fixture/{z}/{x}/{y}.pbf`]}),
  })});
  page.on('pageerror', error => report.errors.push(error.message));
  await page.evaluateOnNewDocument(site => {
    Object.defineProperty(navigator, 'gpu', {value: undefined});
    globalThis.__hookechoMapTraceEnabled = true;
    localStorage.clear();
    localStorage.setItem('hookecho-settings', JSON.stringify({setup_done: true,
      seeded_workspaces: true, default_site: site, radar_data_level: 'LevelII', radar_feed: 'ArchiveOnly', live_loop_frames: 1}));
    let bridge;
    Object.defineProperty(globalThis, '__decodeVolume', {
      configurable: true, get: () => bridge,
      set: value => {
        globalThis.__pipelineBridge = value;
        bridge = (bytes, op, context) => {
          if (op === 'bin') globalThis.__binInput ??= bytes.slice();
          if (op === 'bin' && globalThis.__pipelineNoBinWorker) return Promise.reject(Error('worker unavailable'));
          const promise = value(bytes, op, context);
          promise.then(result => { if (op === 'bin') globalThis.__binResult ??= result.slice(); }, () => {});
          return promise; // Preserve Rust's cancellation hook and optional exact frame context.
        };
        bridge.timings = value.timings;
      },
    });
  }, site);
  await page.goto(base, {waitUntil: 'domcontentloaded'});
  await page.waitForFunction(() => globalThis.__binResult && globalThis.__hookechoMapTrace?.frames.length > 0, {timeout: 90000});
  await renderedScan(page, site);
  const bin = await page.evaluate(async () => {
    const glue = performance.getEntriesByType('resource').find(e => /\/dist\/hookecho-[a-f0-9]+\.js/.test(e.name)).name;
    const wasm = await import(glue);
    const direct = wasm.bin_radar_display(globalThis.__binInput.slice());
    const worker = globalThis.__binResult;
    const outputSha256 = [...new Uint8Array(await crypto.subtle.digest('SHA-256', worker))]
      .map(byte => byte.toString(16).padStart(2, '0')).join('');
    return {equal: direct.length === worker.length && direct.every((v, i) => v === worker[i]),
      inputBytes: globalThis.__binInput.length, bytes: worker.length, outputSha256};
  });
  assert(bin.equal, 'worker binning must exactly match the inline fallback');
  report.checks.binRoundTrip = bin;

  if (process.env.HOOKECHO_BENCH === '1') {
    report.benchmark = await page.evaluate(async () => {
      const glue = performance.getEntriesByType('resource').find(e => /\/dist\/hookecho-[a-f0-9]+\.js/.test(e.name)).name;
      const wasm = await import(glue);
      const events = JSON.parse(wasm.radar_trace());
      const at = (stage, op) => events.find(e => e.stage === stage && (!op || e.details.op === op)).monotonic_ms;
      const samples = [];
      for (let i = 0; i < 18; i++) {
        const start = performance.now();
        wasm.bin_radar_display(globalThis.__binInput);
        if (i >= 3) samples.push(performance.now() - start);
      }
      return {
        engineReadyMs: performance.getEntriesByName('hookecho-engine-ready')[0]?.startTime,
        initializedMs: performance.getEntriesByName('hookecho-initialized')[0]?.startTime,
        startedMs: performance.getEntriesByName('hookecho-started')[0]?.startTime,
        firstMapFrameMs: globalThis.__hookechoMapTrace.frames[0][0],
        decodeJobMs: at('worker_received', 'decode') - at('worker_queued', 'decode'),
        downloadToDrawMs: at('paint_recorded') - at('download_complete'),
        binJobMs: at('worker_received', 'bin') - at('bin_queued'),
        medianWasmBinMs: samples.sort((a, b) => a - b)[7],
      };
    });
  }

  // Exercise malformed jobs without retiring the worker, then prove the next job succeeds.
  assert(await page.evaluate(async () => {
    let rejected = 0;
    for (const op of ['bin', 'mrms']) {
      try { await globalThis.__pipelineBridge(new Uint8Array([255]), op); }
      catch { rejected++; }
    }
    const result = await globalThis.__pipelineBridge(globalThis.__binInput.slice(), 'bin');
    return rejected === 2 && result.length === globalThis.__binResult.length;
  }));
  report.checks.badJobRecovery = true;

  if (process.env.HOOKECHO_MRMS_FIXTURE) {
    // Postcard's string/vector lengths and usize are unsigned LEB128; Option<usize> adds a tag.
    const varint = number => {const bytes = []; do {const byte = number & 127; number = Math.floor(number / 128); bytes.push(byte | (number ? 128 : 0));} while (number); return Buffer.from(bytes);};
    const product = Buffer.from('CONUS/MergedReflectivityQCComposite_00.50');
    const gzip = await fs.readFile(process.env.HOOKECHO_MRMS_FIXTURE);
    const request = Buffer.concat([varint(product.length), product, varint(gzip.length), gzip, Buffer.from([1]), varint(512)]);
    report.mrmsFixture = {format: 'MRMS gzip GRIB2', inputBytes: gzip.length,
      inputSha256: createHash('sha256').update(gzip).digest('hex')};
    report.jobs = await page.evaluate(async base64 => {
      const bytes = Uint8Array.from(atob(base64), c => c.charCodeAt(0));
      const glue = performance.getEntriesByType('resource').find(e => /\/dist\/hookecho-[a-f0-9]+\.js/.test(e.name)).name;
      const wasm = await import(glue);
      const results = [];
      let expected;
      for (const mode of ['worker', 'inline']) {
        let ticks = 0;
        const timer = setInterval(() => ticks++, 8);
        const start = performance.now();
        let result;
        try { result = mode === 'worker' ? await globalThis.__pipelineBridge(bytes.slice(), 'mrms') : wasm.decode_mrms(bytes.slice()); }
        finally { clearInterval(timer); }
        const elapsedMs = performance.now() - start;
        if (expected && (result.length !== expected.length || !result.every((v, i) => v === expected[i]))) throw Error('MRMS native/display worker output changed');
        expected = result;
        const outputSha256 = [...new Uint8Array(await crypto.subtle.digest('SHA-256', result))]
          .map(byte => byte.toString(16).padStart(2, '0')).join('');
        results.push({mode, elapsedMs, timerTicksDuringJob: ticks, outputBytes: result.length, outputSha256});
      }
      return results;
    }, request.toString('base64'));
    assert(report.jobs[0].timerTicksDuringJob > 0, 'the page must stay schedulable while MRMS decodes');
    report.checks.mrmsRoundTrip = true;
  } else {
    report.mrmsFixture = 'not supplied; set HOOKECHO_MRMS_FIXTURE to exercise MRMS round-trips';
  }
  if (checkQuad) {
    await clickTarget(page, 'Quad Pane');
    // Match upload tokens to draws. A map or a legend alone is not a loaded product.
    const draws = await page.waitForFunction(async site => {
      const glue = performance.getEntriesByType('resource').find(e => /\/dist\/hookecho-[a-f0-9]+\.js/.test(e.name)).name;
      const events = JSON.parse((await import(glue)).radar_trace());
      const object = events.find(e => e.stage === 'upload_requested' && e.details.site === site)?.object;
      const moments = ['Reflectivity', 'Velocity', 'CorrelationCoefficient', 'DifferentialReflectivity'];
      if (!object || !moments.every((moment, pane) => events.some(e =>
        e.stage === 'upload_requested' && e.object === object && e.details.moment === moment &&
        events.some(p => p.stage === 'paint_recorded' && p.details.pane === pane && p.details.token === e.details.token)
      ))) return false;
      const decodes = events.filter(e => e.stage === 'worker_queued' && e.details.op === 'decode' && e.object === object);
      return {object, moments, decodes: decodes.length};
    }, {timeout: 30000}, site);
    report.checks.quad = await draws.jsonValue();
    assert.equal(report.checks.quad.decodes, 1, 'Quad should reuse the loaded Level II scan');
    await clickTarget(page, 'Local radar');
  }
  await page.evaluateOnNewDocument(() => {globalThis.__pipelineNoBinWorker = true;});
  await page.reload({waitUntil: 'domcontentloaded'});
  await page.waitForFunction(() => globalThis.__binInput && !document.getElementById('boot'), {timeout: 90000});
  // Check the same upload token all the way to the draw call. This also
  // works in the lightweight UI, which has no diagnostics command palette.
  await renderedScan(page, site);
  assert(await page.evaluate(() => !globalThis.__binResult), 'forced fallback unexpectedly used worker');
  report.checks.inlineFallbackUploads = true;
  assert.deepEqual(report.errors, []);
  await page.screenshot({path: `${output}/radar.png`});
} finally {
  await fs.writeFile(`${output}/report.json`, JSON.stringify(report, null, 2));
  await browser.close();
}
console.log(JSON.stringify(report));
