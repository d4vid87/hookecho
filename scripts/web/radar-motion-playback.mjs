// Run against a local build or the deployed app. HEADFUL=1 uses the desktop GPU.
// Set RADAR_FRAME_DIR to replay the same downloaded archive objects across builds.
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import {createHash} from 'node:crypto';
import {gunzipSync} from 'node:zlib';
import puppeteer from 'puppeteer';
import {fixtureRadar} from './fixtures/radar.mjs';

const output = process.env.HOOKECHO_MOTION_OUTPUT ?? '/tmp/hookecho-radar-motion-web';
const cache = process.env.RADAR_FRAME_DIR ?? path.join(output, 'frames');
const base = process.env.HOOKECHO_URL ?? 'http://127.0.0.1:8765/';
const source = 'https://unidata-nexrad-level2.s3.amazonaws.com/2013/05/20/KTLX/';
const longLoop = process.env.LONG_LOOP === '1';
const archiveTimes = ['201229', '201643', '202058', '202511', '202928', '203346'];
if (longLoop) {
  archiveTimes.unshift('200356', '200811');
  archiveTimes.push('203800', '204215', '204630', '205045', '205459', '205914');
}
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
await fs.mkdir(cache, {recursive: true});
await fs.mkdir(output, {recursive: true});

const latest = new Date(Math.floor(Date.now() / 60000) * 60000 - 60000);
const slots = archiveTimes.map((_, index) =>
  new Date(+latest - (archiveTimes.length - 1 - index) * 60000).toISOString());
const times = slots.map(slot => slot.slice(11, 19).replaceAll(':', ''));
const recordedDates = Object.fromEntries(slots.map((slot, index) => [times[index], slot.slice(0, 10)]));
const records = await Promise.all(archiveTimes.map(async (time, index) => {
  const key = `KTLX20130520_${time}_V06.gz`;
  const file = path.join(cache, key);
  const compressed = await fs.readFile(file).catch(async error => {
    if (error.code !== 'ENOENT') throw error;
    const result = await fetch(source + key, {signal: AbortSignal.timeout(60000)});
    assert(result.ok, `${key}: HTTP ${result.status}`);
    const bytes = Buffer.from(await result.arrayBuffer());
    await fs.writeFile(file, bytes);
    return bytes;
  });
  return {time: times[index], bytes: gunzipSync(compressed), key,
    sha256: createHash('sha256').update(compressed).digest('hex')};
}));
assert.equal(new Set(records.map(record => record.sha256)).size, archiveTimes.length);
const volumes = Object.fromEntries(records.map(record => [record.time, record.bytes]));
const missing = process.env.MISSING_SCAN === '1' ? records[2].time : null;
const coldStart = longLoop || process.env.COLD_START === '1';
const headful = process.env.HEADFUL === '1';
const browser = await puppeteer.launch({headless: !headful,
  executablePath: process.env.CHROME_BIN ?? '/usr/bin/chromium',
  args: headful ? ['--no-sandbox', ...(process.env.WAYLAND_DISPLAY ? ['--ozone-platform=wayland'] : [])]
    : ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader']});
const system = await browser.target().createCDPSession();
const {gpu} = await system.send('SystemInfo.getInfo');
const report = {base, browser: await browser.version(), headful, gpu,
  frames: records.map(({key, time, sha256}) => ({key, time, sha256})), trials: []};
try {
  for (const speed of [4, 8]) {
    const context = await browser.createBrowserContext();
    try {
      const page = await context.newPage();
      await page.setViewport({width: 1440, height: 1000, deviceScaleFactor: 1});
      await page.setBypassServiceWorker(true);
      const cdp = await page.createCDPSession();
      await cdp.send('Performance.enable');
      const errors = [];
      page.on('pageerror', error => errors.push(error.message));
      const requests = await fixtureRadar(page, {recordedVolumes: volumes, recordedDates,
        networkState: {failFrame: missing, slowFrame: coldStart ? {time: times[longLoop ? 9 : 2], delayMs: 4000} : null}, alertsResponse: () => ({
        status: 200, contentType: 'application/geo+json', body: JSON.stringify({type: 'FeatureCollection', features: [{
          type: 'Feature', geometry: {type: 'Polygon', coordinates: [[[-97.69, 35.5], [-97.2, 35.49],
            [-97.25, 35.14], [-97.64, 35.18], [-97.69, 35.5]]]},
          properties: {id: 'urn:fixture:radar-motion', event: 'Tornado Warning', areaDesc: 'Playback fixture',
            sent: new Date(Date.now() - 1800000).toISOString(), expires: new Date(Date.now() + 1800000).toISOString(),
            status: 'Actual', urgency: 'Immediate', severity: 'Extreme', certainty: 'Observed'},
        }]}),
      })});
      await page.evaluateOnNewDocument(({speed, count, longLoop}) => {
        localStorage.setItem('hookecho-settings', JSON.stringify({setup_done: true, seeded_workspaces: true,
          default_site: 'KTLX', radar_feed: 'ArchiveOnly', live_loop_frames: count, pause_while_panning: false,
          ...(longLoop ? {web_radar_memory_mib: 768} : {}),
          ...(speed === 8 ? {} : {source_animation_speeds: {radar: speed}}), mute_alerts: true}));
        globalThis.__hookechoMapTraceEnabled = true;
        globalThis.motionInputs = [];
        addEventListener('wheel', () => motionInputs.push([performance.now(), globalThis.__hookechoMapTrace?.frames.at(-1)?.[3]]),
          {capture: true, passive: true});
      }, {speed, count: records.length, longLoop});
      await page.goto(new URL('#goto=KTLX,-97.28,35.33,8', base).href, {waitUntil: 'domcontentloaded'});
      await page.waitForFunction(() => !document.getElementById('boot') && globalThis.__hookechoMapTrace?.frames.length,
        {timeout: 90000});
      await page.evaluate(async () => {
        const url = performance.getEntriesByType('resource').find(entry =>
          /\/dist\/hookecho-[a-f0-9]+\.js$/.test(new URL(entry.name).pathname))?.name;
        if (!url) throw new Error('HookEcho web glue not found');
        const {radar_trace} = await import(url);
        globalThis.motionRadarTrace = () => JSON.parse(radar_trace());
      });
      await page.waitForFunction(() => motionRadarTrace().some(event => event.stage === 'paint_recorded'), {timeout: 90000});
      // Use an unobstructed part of the map, away from the warning fixture and station marker.
      const cursor = {x: 1060, y: 432};
      await page.mouse.click(cursor.x, cursor.y);
      const start = await page.evaluate(() => motionRadarTrace().at(-1).monotonic_ms);
      await page.keyboard.press('Space');
      if (coldStart) {
        const firstLap = await page.waitForFunction(({start, count}) => {
          const events = motionRadarTrace();
          const uploads = new Map(events.filter(event => event.stage === 'upload_requested')
            .map(event => [event.details.token, event.object]));
          const scans = events.filter(event => event.stage === 'paint_recorded' && event.monotonic_ms > start)
            .map(event => [uploads.get(event.details.token), event.monotonic_ms])
            .filter(([object]) => object).filter(([object], index, records) => object !== records[index - 1]?.[0]);
          return scans.length >= count ? scans.slice(0, count) : false;
        }, {timeout: 60000}, {start, count: times.length}).then(result => result.jsonValue());
        assert.deepEqual(firstLap.map(([object]) => /_(\d{6})_V\d{2}$/.exec(object)?.[1]), times,
          'the first lap must paint each scan in order despite the delayed download');
        const gaps = firstLap.slice(1).map(([, time], index) => time - firstLap[index][1]);
        assert(gaps.every(gap => gap < 1000 / speed + 125), `first lap held on a scan: ${gaps}`);
        console.log(`Cold ${speed} fps first lap painted ${times.length} ordered scans (max gap ${Math.max(...gaps).toFixed(1)} ms)`);
      }
      const scanMs = 1000 / speed;
      const lastScanMs = 2000;
      const lapMs = (records.length - Number(Boolean(missing)) - 1) * scanMs + lastScanMs;
      for (const trial of ['cold', 'warm', 'warm-wheel']) {
        if (trial === 'warm') {
          await page.waitForFunction(expected => {
            const events = motionRadarTrace();
            const uploads = new Map(events.filter(event => event.stage === 'upload_requested')
              .map(event => [event.details.token, event.object]));
            return new Set(events.filter(event => event.stage === 'paint_recorded')
              .map(event => uploads.get(event.details.token)).filter(Boolean)).size >= expected;
          }, {timeout: 45000}, records.length - Number(Boolean(missing))).catch(async error => {
            report.warmupFailure = {speed, trace: await page.evaluate(() => motionRadarTrace()), requests};
            await page.screenshot({path: path.join(output, `warmup-failure-${speed}.png`)});
            throw error;
          });
        }
        const {lastPaint, lastCamera} = await page.evaluate(() => {
          globalThis.__hookechoMapTrace = {version: 1, frames: [], dropped: 0};
          globalThis.motionInputs = [];
          return {lastPaint: motionRadarTrace().at(-1)?.monotonic_ms, lastCamera: performance.now()};
        });
        const downloads = requests.volume;
        if (trial === 'warm-wheel' && process.env.COMPOSITOR_TRACE === '1') {
          await page.tracing.start({path: path.join(output, `compositor-${speed}.json`),
            categories: ['cc', 'viz', 'gpu', 'devtools.timeline']});
        }
        const wheel = async () => {
          if (trial !== 'warm-wheel') return;
          await page.mouse.move(cursor.x, cursor.y);
          for (let burst = 0; burst < Math.ceil(3 * lapMs / 100); burst++) {
            await Promise.all(Array.from({length: 6}, () => cdp.send('Input.dispatchMouseEvent', {
              type: 'mouseWheel', ...cursor, deltaX: 0, deltaY: burst % 2 ? 12 : -12,
            })));
            await wait(100);
          }
        };
        await Promise.all([wheel(), wait(3 * lapMs + 500)]);
        const end = await page.evaluate(() => ({
          paint: motionRadarTrace().at(-1)?.monotonic_ms, camera: performance.now(),
        }));
        if (trial === 'warm-wheel' && process.env.COMPOSITOR_TRACE === '1') await page.tracing.stop();
        const {paints, moving, latency, map} = await page.evaluate(({lastPaint, lastCamera, end}) => {
          const history = motionRadarTrace();
          const uploads = new Map(history.filter(event => event.stage === 'upload_requested')
            .map(event => [event.details.token, event]));
          const paints = history.filter(event => event.stage === 'paint_recorded'
              && event.monotonic_ms > lastPaint && event.monotonic_ms <= end.paint)
            .map(event => [event.monotonic_ms, uploads.get(event.details.token)?.object,
              uploads.get(event.details.token)?.details.display_time])
            .filter(event => event[1]).filter((event, index, events) => event[1] !== events[index - 1]?.[1]);
          const frames = __hookechoMapTrace.frames.filter(frame => frame[0] >= lastCamera && frame[0] <= end.camera);
          return {paints,
            map: {frames: frames.length, dropped: __hookechoMapTrace.dropped,
              zooms: [...new Set(frames.map(frame => frame[3]))],
              inputEvents: motionInputs.filter(input => input[0] >= lastCamera && input[0] <= end.camera).length},
            moving: frames.slice(1).flatMap((frame, i) => frame[10] && frames[i][10] ? [frame[0] - frames[i][0]] : []),
            latency: motionInputs.filter(input => input[0] >= lastCamera && input[0] <= end.camera).map(([at, zoom]) => {
              const frame = frames.find(frame => frame[0] >= at && frame[3] !== zoom);
              return frame ? frame[0] - at : null;
            })};
        }, {lastPaint, lastCamera, end});
        const intervals = paints.slice(1).map((paint, i) => paint[0] - paints[i][0]);
        for (const [, object, timestamp] of paints) {
          const index = times.findIndex(time => object.includes(`_${time}_`));
          assert(index >= 0, `unexpected scan draw ${object}`);
          const time = archiveTimes[index];
          const volumeStart = Date.parse(`2013-05-20T${time.slice(0, 2)}:${time.slice(2, 4)}:${time.slice(4)}Z`);
          const elapsed = Date.parse(timestamp) - volumeStart;
          assert(elapsed >= 0 && elapsed <= 120000, `draw ${object} reported observation ${timestamp}`);
        }
        const sorted = [...moving].sort((a, b) => a - b);
        const order = times.filter(time => time !== missing);
        const drawnOrder = paints.map(([, object]) => order.findIndex(time => object.includes(`_${time}_`)));
        const ordered = drawnOrder.every((index, i) => index >= 0
          && (i === 0 || index === (drawnOrder[i - 1] + 1) % order.length));
        const wrapIntervals = intervals.filter((_, i) => drawnOrder[i + 1] === 0);
        const withinOneRefresh = intervals.filter((ms, i) => {
          const expectedMs = drawnOrder[i + 1] === 0 ? lastScanMs : scanMs;
          return Math.abs(ms - expectedMs) <= 1000 / 60;
        }).length / intervals.length || 0;
        const {metrics} = await cdp.send('Performance.getMetrics');
        const row = {speed, trial, downloads: requests.volume - downloads, distinct: new Set(paints.map(paint => paint[1])).size,
          ordered, jsHeapBytes: metrics.find(metric => metric.name === 'JSHeapUsedSize')?.value,
          p95MovingMs: sorted[Math.ceil(sorted.length * .95) - 1] ?? null,
          withinOneRefresh, wrapIntervals,
          paints, intervals, latency, map};
        report.trials.push(row);
        const {paints: _paints, intervals: _intervals, latency: _latency, map: _map, ...summary} = row;
        console.log(JSON.stringify(summary));
      }
      assert.deepEqual(errors, []);
      assert(requests.alertsRequests.length > 0, 'warning request must reach the fixture');
      if (process.env.CAPTURE_SCENE === '1') await page.screenshot({path: path.join(output, `scene-${speed}.png`)});
      if (missing) {
        assert(requests.aborted.some(url => url.includes(`_${missing}_`)), 'missing scan must reach the fixture');
        const warm = report.trials.find(row => row.speed === speed && row.trial === 'warm');
        assert.equal(warm.distinct, records.length - 1, 'every available scan must play despite a missing neighbor');
        assert(warm.ordered, 'ready scans must stay in sequence around a missing scan');
        assert(warm.paints.every(([, object, timestamp]) => timestamp && !object.includes(`_${missing}_`)),
          'each draw must identify its actual scan and observation time');
      } else if (process.env.ENFORCE_GATES === '1') {
        for (const row of report.trials.filter(row => row.speed === speed && row.trial.startsWith('warm'))) {
          assert.equal(row.downloads, 0);
          assert.equal(row.distinct, records.length);
          assert(row.ordered, 'scan order must be preserved across a wrap');
          assert(row.intervals.length >= 3 * records.length - 1, 'insufficient observed frame transitions');
          assert(row.wrapIntervals.length >= 2, 'expected multiple end-of-loop holds');
          assert(row.wrapIntervals.every(ms => Math.abs(ms - lastScanMs) <= 1000 / 30), 'newest scan hold missed its deadline');
          assert(row.withinOneRefresh >= .95, 'scan pacing missed the display deadline');
          if (row.trial === 'warm-wheel') {
            assert(row.map.inputEvents > 0 && row.map.zooms.length > 1, 'wheel burst did not move the map');
            assert(row.map.dropped === 0 && row.p95MovingMs && row.p95MovingMs <= 20, 'moving frame p95 exceeds 20ms');
          }
        }
      }
    } finally {
      await context.close();
    }
  }
} finally {
  await fs.writeFile(path.join(output, 'report.json'), JSON.stringify(report, null, 2));
  await browser.close();
}
