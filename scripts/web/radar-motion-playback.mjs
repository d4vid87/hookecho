// Run against a local build or the deployed app. HEADFUL=1 uses the desktop GPU.
// Set RADAR_FRAME_DIR to replay the same downloaded archive objects across builds.
// EXERCISE_MODES=1 checks the full workbench. Use EXERCISE_MODES=sweep for the default viewer.
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import {createHash} from 'node:crypto';
import {gunzipSync, gzipSync} from 'node:zlib';
import puppeteer from 'puppeteer';
import {fixtureRadar} from './fixtures/radar.mjs';
import {clickTarget, installUiTargets} from './fixtures/ui.mjs';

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

// The viewer checks the observation inside the scan, independent of its listing.
// Set only this test tab's clock to just after the last recorded volume.
const latest = new Date('2013-05-20T' + archiveTimes.at(-1).match(/../g).join(':') + 'Z');
const nextTime = longLoop ? '210330' : '203800';
const epoch = +latest + 5 * 60_000;
const slots = archiveTimes.map((_, index) =>
  new Date(+latest - (archiveTimes.length - 1 - index) * 60000).toISOString());
const times = slots.map(slot => slot.slice(11, 19).replaceAll(':', ''));
const recordedDates = Object.fromEntries(slots.map((slot, index) => [times[index], slot.slice(0, 10)]));
async function fetchScan(time, slot = time) {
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
  return {time: slot, bytes: gunzipSync(compressed), key,
    sha256: createHash('sha256').update(compressed).digest('hex')};
}
const records = await Promise.all(archiveTimes.map((time, i) => fetchScan(time, times[i])));
assert.equal(new Set(records.map(record => record.sha256)).size, archiveTimes.length);
const volumes = Object.fromEntries(records.map(record => [record.time, record.bytes]));
const missing = process.env.MISSING_SCAN === '1' ? records[2].time : null;
const coldStart = longLoop || process.env.COLD_START === '1';
const headful = process.env.HEADFUL === '1';
const sweep = process.env.EXERCISE_MODES === 'sweep';
const exerciseModes = (sweep || process.env.EXERCISE_MODES === '1') && !missing;
const mrmsProduct = 'HAWAII/MergedReflectivityQCComposite_00.50';
const mrmsFiles = new Map();
if (exerciseModes && !sweep) {
  for (const [index, time] of ['000057', '000258', '000458'].entries()) {
    const file = `MRMS_MergedReflectivityQCComposite_00.50_20261206-${time}.grib2.gz`;
    const saved = path.join(cache, file);
    const body = await fs.readFile(saved).catch(async error => {
      if (error.code !== 'ENOENT') throw error;
      const result = await fetch(`https://noaa-mrms-pds.s3.amazonaws.com/${mrmsProduct}/20261206/${file}`,
        {signal: AbortSignal.timeout(60000)});
      assert(result.ok, `${file}: HTTP ${result.status}`);
      const bytes = Buffer.from(await result.arrayBuffer());
      await fs.writeFile(saved, bytes);
      return bytes;
    });
    const fake = new Date(+latest - (2 - index) * 120_000).toISOString();
    const day = fake.slice(0, 10).replaceAll('-', '');
    const stamp = fake.slice(11, 19).replaceAll(':', '');
    const grib = gunzipSync(body);
    // The live window uses the GRIB identification time as well as the catalog key.
    assert.equal(grib.toString('ascii', 0, 4), 'GRIB');
    assert.equal(grib[20], 1);
    grib.writeUInt16BE(Number(day.slice(0, 4)), 28);
    Buffer.from([day.slice(4, 6), day.slice(6, 8), stamp.slice(0, 2),
      stamp.slice(2, 4), stamp.slice(4, 6)].map(Number)).copy(grib, 30);
    mrmsFiles.set(`${mrmsProduct}/${day}/${file.replace(`20261206-${time}`, `${day}-${stamp}`)}`, gzipSync(grib));
  }
}
const headlessFlags = process.env.HOOKECHO_VULKAN === '1'
  ? ['--enable-gpu', '--use-angle=vulkan', '--enable-features=Vulkan']
  : ['--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'];
const browser = await puppeteer.launch({headless: !headful,
  executablePath: process.env.CHROME_BIN ?? '/usr/bin/chromium',
  args: headful ? ['--no-sandbox', ...(process.env.WAYLAND_DISPLAY ? ['--ozone-platform=wayland'] : [])]
    : ['--no-sandbox', ...headlessFlags]});
const system = await browser.target().createCDPSession();
const {gpu} = await system.send('SystemInfo.getInfo');
const report = {base, browser: await browser.version(), headful, gpu, scenarios: [],
  frames: records.map(({key, time, sha256}) => ({key, time, sha256})), trials: []};
try {
  const lastScanMs = 2000;
  for (const speed of exerciseModes ? [8] : [4, 8]) {
    const context = await browser.createBrowserContext();
    const page = await context.newPage();
    try {
      await page.setViewport({width: 1440, height: 1000, deviceScaleFactor: 1});
      await page.setBypassServiceWorker(true);
      if (exerciseModes) await installUiTargets(page);
      const cdp = await page.createCDPSession();
      await cdp.send('Performance.enable');
      const errors = [];
      page.on('pageerror', error => errors.push(error.message));
      const networkState = {failFrame: missing,
        slowFrame: coldStart ? {time: times[longLoop ? 9 : 2], delayMs: 4000} : null};
      const requests = await fixtureRadar(page, {recordedVolumes: volumes, recordedDates,
        emptyOverlays: true,
        warningArchiveResponse: () => ({status: 200, contentType: 'application/geo+json',
          body: JSON.stringify({type: 'FeatureCollection', features: []})}),
        mrmsResponse: exerciseModes && !sweep ? url => {
          if (url.searchParams.has('list-type')) {
            const prefix = url.searchParams.get('prefix');
            const keys = [...mrmsFiles.keys()].filter(key => key.startsWith(prefix));
            return {status: 200, contentType: 'application/xml', body: `<ListBucketResult>${keys
              .map(key => `<Contents><Key>${key}</Key></Contents>`).join('')}</ListBucketResult>`};
          }
          const key = url.pathname.split('noaa-mrms-pds.s3.amazonaws.com/').at(-1).replace(/^\//, '');
          const body = mrmsFiles.get(key);
          return {status: body ? 200 : 404, contentType: 'application/octet-stream', body};
        } : undefined,
        networkState, alertsResponse: () => ({
        status: 200, contentType: 'application/geo+json', body: JSON.stringify({type: 'FeatureCollection', features: [{
          type: 'Feature', geometry: {type: 'Polygon', coordinates: [[[-97.69, 35.5], [-97.2, 35.49],
            [-97.25, 35.14], [-97.64, 35.18], [-97.69, 35.5]]]},
          properties: {id: 'urn:fixture:radar-motion', event: 'Tornado Warning', areaDesc: 'Playback fixture',
            sent: new Date(epoch - 1800000).toISOString(), expires: new Date(epoch + 1800000).toISOString(),
            status: 'Actual', urgency: 'Immediate', severity: 'Extreme', certainty: 'Observed'},
        }]}),
      })});
      await page.evaluateOnNewDocument(({speed, count, longLoop, exerciseModes, epoch, sweep}) => {
        const OriginalDate = Date;
        const offset = epoch - OriginalDate.now();
        globalThis.Date = class extends OriginalDate {
          static now() { return OriginalDate.now() + offset; }
          constructor(...args) { super(...(args.length ? args : [OriginalDate.now() + offset])); }
        };
        localStorage.setItem('hookecho-settings', JSON.stringify({setup_done: true, seeded_workspaces: true,
          // The fixtures contain Level II volumes only. Auto may select a Level III feed.
          default_site: 'KTLX', radar_data_level: 'LevelII', radar_feed: 'ArchiveOnly',
          live_loop_frames: count, pause_while_panning: false,
          ...(longLoop ? {web_radar_memory_mib: 768} : {}),
          ...(exerciseModes ? {poll_interval_secs: 2} : {}),
          ...(sweep ? {radar_layout: {version: 1, active: null, saved: {
            Test: {playback: {at: [0.5, 0], scale: 1.1}},
          }}} : {}),
          source_animation_speeds: {radar: speed}, mute_alerts: true}));
        globalThis.__hookechoMapTraceEnabled = true;
        globalThis.motionInputs = [];
        addEventListener('wheel', () => motionInputs.push([performance.now(), globalThis.__hookechoMapTrace?.frames.at(-1)?.[3]]),
          {capture: true, passive: true});
      }, {speed, count: records.length, longLoop, exerciseModes, epoch, sweep});
      await page.goto(new URL('#goto=KTLX,-97.28,35.33,8', base).href, {waitUntil: 'domcontentloaded'});
      await page.waitForFunction(() => !document.getElementById('boot') && globalThis.__hookechoMapTrace?.frames.length,
        {timeout: 90000});
      if (exerciseModes) await page.evaluate(() => document.getElementById('dismiss-install')?.click());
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
      const lapMs = (records.length - Number(Boolean(missing)) - 1) * scanMs + lastScanMs;
      for (const trial of exerciseModes ? ['cold', 'warm'] : ['cold', 'warm', 'warm-wheel']) {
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
        const compositorPath = trial === 'warm-wheel' && process.env.COMPOSITOR_TRACE === '1'
          ? path.join(output, `compositor-${speed}.json`) : null;
        if (compositorPath) {
          await page.tracing.start({path: compositorPath,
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
        if (compositorPath) await page.tracing.stop();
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
          // Measure CPU work for the same moving frames separately from the time
          // between samples. These diagnostics never replace the frame pacing gate.
          const movingIds = new Set(frames.filter(frame => frame[10]).map(frame => frame[2]));
          const paneMs = (__hookechoMapTrace.costs ?? [])
            .filter(cost => cost[1] === 0 && movingIds.has(cost[2])).map(cost => cost[4]).sort((a, b) => a - b);
          return {paints,
            map: {frames: frames.length, dropped: __hookechoMapTrace.dropped,
              paneUiP95Ms: paneMs[Math.ceil(paneMs.length * .95) - 1] ?? null,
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
          paneUiP95Ms: map.paneUiP95Ms,
          p95MovingMs: sorted[Math.ceil(sorted.length * .95) - 1] ?? null,
          withinOneRefresh, wrapIntervals,
          paints, intervals, latency, map};
        if (compositorPath) {
          const {traceEvents} = JSON.parse(await fs.readFile(compositorPath, 'utf8'));
          const presented = [...new Set(traceEvents.filter(event => event.name === 'AnimationFrame::Presentation')
            .map(event => event.ts))].sort((a, b) => a - b);
          const gaps = presented.slice(1).map((time, i) => (time - presented[i]) / 1000).sort((a, b) => a - b);
          row.compositor = {presentations: presented.length, p95IntervalMs: gaps[Math.ceil(gaps.length * .95) - 1] ?? null};
        }
        report.trials.push(row);
        const {paints: _paints, intervals: _intervals, latency: _latency, map: _map, ...summary} = row;
        console.log(JSON.stringify(summary));
      }
      assert.deepEqual(errors, []);
      assert(requests.alertsRequests.length > 0, 'warning request must reach the fixture');
      // Verify the composited map after timing. A busy frame trace can still
      // accompany a blank GPU surface. Exclude toolbars and the color scale.
      if (process.env.CAPTURE_SCENE === '1' || process.env.ENFORCE_GATES === '1') {
        const png = await page.screenshot({
          path: process.env.CAPTURE_SCENE === '1' ? path.join(output, `scene-${speed}.png`) : undefined});
        const colored = await page.evaluate(async base64 => {
          const bytes = Uint8Array.from(atob(base64), c => c.charCodeAt(0));
          const image = await createImageBitmap(new Blob([bytes], {type: 'image/png'}));
          const ctx = new OffscreenCanvas(256, 160).getContext('2d');
          ctx.drawImage(image, 80, 160, 1280, 760, 0, 0, 256, 160);
          image.close();
          const {data} = ctx.getImageData(0, 0, 256, 160);
          let count = 0;
          for (let i = 0; i < data.length; i += 4) {
            if (Math.abs(data[i] - data[i + 1]) > 60) count++;
          }
          return count;
        }, Buffer.from(png).toString('base64'));
        assert(colored > 100, `Expected visible KTLX echoes, found only ${colored} colored samples`);
      }
      if (missing) {
        assert(requests.aborted.some(url => url.includes(`_${missing}_`)), 'missing scan must reach the fixture');
        const warm = report.trials.find(row => row.speed === speed && row.trial === 'warm');
        assert.equal(warm.distinct, records.length - 1, 'every available scan must play despite a missing neighbor');
        assert(warm.ordered, 'ready scans must stay in sequence around a missing scan');
        // A missing successor gets one extra scan period, plus headroom for
        // rendering. An idle map must not sleep until the 500 ms buffer poll.
        const gapHolds = warm.intervals.filter((_, i) => warm.paints[i][1].includes(`_${times[1]}_`));
        assert(gapHolds.length && gapHolds.every(ms => ms <= 2 * scanMs + 125),
          `failed scan blocked the next ready scan at ${speed} fps: ${gapHolds}`);
        assert(warm.paints.every(([, object, timestamp]) => timestamp && !object.includes(`_${missing}_`)),
          'each draw must identify its actual scan and observation time');
      }
      if (exerciseModes && speed === 8) {
        const available = name => page.evaluate(name =>
          Boolean(globalThis.__hookechoUiTargets?.controls[name]?.length), name);
        const expand = async name => {
          for (const opener of ['Full playback controls', 'Playback status — open full controls', 'Full playback controls']) {
            if (await available(name)) return;
            if (await available(opener)) await clickTarget(page, opener);
          }
        };
        const readyPaints = await page.evaluate(() => {
          globalThis.radarPaints = () => {
            const events = motionRadarTrace();
            const uploads = new Map(events.filter(event => event.stage === 'upload_requested')
              .map(event => [event.details.token, event.details]));
            return events.filter(event => event.stage === 'paint_recorded')
              .flatMap(event => {
                const frame = uploads.get(event.details.token);
                return frame ? [{ ...frame, pane: event.details.pane, drawn: event.monotonic_ms }] : [];
              });
          };
          return radarPaints().at(-1).drawn;
        });
        await page.waitForFunction(({object, since}) => radarPaints().some(paint =>
          paint.drawn > since && paint.object?.includes(object)),
        {timeout: 15000}, {object: times[1], since: readyPaints});
        // One slow volume must survive the next poll, even as cache hits clear
        // the foreground loading flag. Use a distinct observation for the new head.
        const {time: addedKey, bytes} = await fetchScan(nextTime);
        const recordedAt = await page.evaluate(() => radarPaints().at(-1).drawn);
        networkState.slowFrame = {time: addedKey, delayMs: 3500};
        volumes[addedKey] = bytes;
        recordedDates[addedKey] = slots.at(-1).slice(0, 10);
        await page.waitForFunction(({key, since}) => radarPaints().some(paint =>
          paint.drawn > since && paint.object?.includes(key)), {timeout: 90000}, {key: addedKey, since: recordedAt});
        const afterInsert = await page.evaluate(({since, key}) => {
          const paints = radarPaints().filter(frame => frame.drawn > since && frame.pane === 0);
          return paints.slice(0, paints.findIndex(frame => frame.object?.includes(key)) + 1)
            .map(frame => frame.object);
        }, {since: recordedAt, key: addedKey});
        assert(afterInsert.some((object, index) => object?.includes(times.at(-1))
          && afterInsert[index + 1]?.includes(times[1])),
        'the old head must reach its rewind before a newly arrived scan joins playback');
        assert.equal(requests.radarRequests.filter(url => url.includes(`_${addedKey}_`)).length, 1,
          'a poll must not replace an in-flight volume during playback');
        networkState.slowFrame = null;
        report.scenarios.push('slow new live scan downloads once and joins the next lap');

        if (sweep) {
          // Exercise the same clock across a locked personal layout and the
          // factory path. A Pause label alone cannot prove scans kept moving.
          for (const [button, active] of [['Use layout Test', 'Test'], ['Use Midnight', null]]) {
            await clickTarget(page, 'Edit top bar');
            await clickTarget(page, 'Saved layouts');
            await clickTarget(page, button);
            await page.waitForFunction(name =>
              JSON.parse(localStorage.getItem('hookecho-settings')).radar_layout?.active === name,
            {timeout: 15000}, active);
            assert(await available('Pause radar loop'));
            const last = await page.evaluate(() => radarPaints().at(-1));
            await page.waitForFunction(last => radarPaints().some(paint =>
              paint.pane === 0 && paint.drawn > last.drawn && paint.object !== last.object),
            {timeout: 15000}, last);
          }
          report.scenarios.push('playback continues through a saved layout and back to Midnight');
          await clickTarget(page, 'Pause radar loop');
          await clickTarget(page, 'Loop speed');
          await clickTarget(page, '30 min');
          await page.waitForFunction(() => JSON.parse(localStorage.getItem('hookecho-settings'))
            ?.live_loop_minutes === 30, {timeout: 15000});
          await clickTarget(page, 'Close controls');
          report.scenarios.push('Sweep saves a 30-minute loop');
          await clickTarget(page, 'Dual Pane');
          const linkStart = await page.evaluate(() => radarPaints().at(-1).drawn);
          if (await available('Play radar loop')) await clickTarget(page, 'Play radar loop');
          await waitForLinkedPlayback(page, linkStart);
          await checkMapGestures(page, cdp, cursor);
          continue;
        }

        if (await available('Pause')) await clickTarget(page, 'Pause');
        await expand('Open radar history and playback settings');
        await clickTarget(page, 'Open radar history and playback settings');
        await clickTarget(page, 'Set live loop to 30 minutes');
        await page.waitForFunction(() => JSON.parse(localStorage.getItem('hookecho-settings'))
          ?.live_loop_minutes === 30, {timeout: 15000});
        report.scenarios.push('inline weather-minute preset saves the 30-minute selection');
        await clickTarget(page, 'Play radar cuts');
        await clickTarget(page, 'Close history and playback');
        await page.mouse.click(cursor.x, cursor.y);
        await page.keyboard.press('Space');
        const cutStart = await page.evaluate(() => radarPaints().at(-1).drawn);
        await page.waitForFunction(since => {
          const cuts = radarPaints().filter(frame => frame.drawn > since
            && typeof frame.selected_cut_end_ms === 'number');
          return cuts.some((cut, i) => i > 0 && cut.object === cuts[i - 1].object
            && cut.selected_cut_end_ms > cuts[i - 1].selected_cut_end_ms);
        }, {timeout: 30000}, cutStart);
        report.scenarios.push('consecutive painted radar cuts in the same volume');

        await clickTarget(page, 'Pause');
        await wait(450);
        const selected = await page.evaluate(() => radarPaints().at(-1));
        await page.keyboard.down('b');
        await page.waitForFunction(selected => {
          const current = radarPaints().at(-1);
          return current.drawn > selected.drawn && current.site === selected.site
            && current.moment === selected.moment && current.display_time < selected.display_time;
        }, {timeout: 15000}, selected);
        const previous = await page.evaluate(() => radarPaints().at(-1));
        assert(Math.abs(previous.elevation_deg - selected.elevation_deg) < .15);
        await page.waitForFunction(({selected, previous}) => {
          const current = radarPaints().at(-1);
          return current.drawn > previous.drawn && current.object === selected.object
            && current.display_time === selected.display_time;
        }, {timeout: 15000}, {selected, previous});
        await page.waitForFunction(previous => {
          const current = radarPaints().at(-1);
          return current.drawn > previous.drawn && current.display_time === previous.display_time;
        }, {timeout: 15000}, previous);
        await page.keyboard.up('b');
        await page.waitForFunction(selected => radarPaints().at(-1).display_time === selected.display_time
          && radarPaints().at(-1).object === selected.object,
          {timeout: 15000}, selected);
        report.scenarios.push('comparison alternates two comparable painted cuts and restores the selected cut');
        const mapChoices = async () => {
          const encoded = await page.evaluate(() => location.hash.replace(/^#scene=/, ''));
          const {workspace} = JSON.parse(Buffer.from(encoded, 'base64url').toString('utf8'));
          return {overlays: workspace.overlays_on, panes: workspace.panes.map(pane => [pane.basemap, pane.fields_on])};
        };
        const sceneBeforePeek = await mapChoices();
        await page.keyboard.down('Shift');
        await page.keyboard.down('b');
        await page.waitForFunction(() => globalThis.__hookechoUiTargets?.controls['Radar only active']?.length);
        assert.deepEqual(await mapChoices(), sceneBeforePeek);
        await page.keyboard.up('b');
        await page.keyboard.up('Shift');
        await page.waitForFunction(() => !globalThis.__hookechoUiTargets?.controls['Radar only active']?.length);
        report.scenarios.push('radar-only hold clears on release with the saved scene unchanged');

        const encoded = await page.evaluate(() => location.hash.replace(/^#scene=/, ''));
        const scene = JSON.parse(Buffer.from(encoded, 'base64url').toString('utf8'));
        const initialPane = scene.workspace.panes[0];
        const initialMotion = scene.products.storm_motion[0];
        const openScene = async () => {
          scene.products.storm_motion = scene.workspace.panes.map(() => initialMotion);
          await page.evaluate(hash => { location.hash = hash; },
            `scene=${Buffer.from(JSON.stringify(scene)).toString('base64url')}`);
        };
        const playButton = async name => {
          await expand(name);
          await clickTarget(page, name);
        };
        scene.workspace = {...scene.workspace, panes: [
          {...initialPane, moment: 'Reflectivity', tilt: 0, srv: false},
          {...initialPane, moment: 'Velocity', tilt: 0, srv: false},
        ], active: 0, link_times: true};
        // Linked panes seek by observation time, so use the archive's actual catalog times.
        for (const [index, time] of archiveTimes.entries()) {
          volumes[time] = records[index].bytes;
          recordedDates[time] = '2013-05-20';
        }
        const archiveTime = '2013-05-20T20:20:58Z';
        Object.assign(scene, {times: [archiveTime, archiveTime], radar_sources: [],
          time_mode: 'exact', lock_source_frame: false});
        const linkStart = await page.evaluate(() => radarPaints().at(-1).drawn);
        await openScene();
        await page.waitForFunction(since => radarPaints().some(frame => frame.pane === 1 && frame.drawn > since),
          {timeout: 45000}, linkStart);
        await playButton('Play');
        await waitForLinkedPlayback(page, linkStart);

        // Restore a single regional mosaic from a real app-generated share scene.
        const layer = 'mrms-hawaii-reflectivity';
        const pane = {...initialPane, show_radar: false, lon: -155.5, lat: 19.7, zoom: 7, fields_on: [layer]};
        scene.workspace = {...scene.workspace, panes: [pane], active: 0, link_times: false, fields_on: [layer]};
        Object.assign(scene, {times: [null], radar_sources: [], time_mode: 'live', lock_source_frame: false});
        await openScene();
        // Fragment restoration can run within the same document; the decoder trace remains
        // available and an independent field event proves the first mosaic reached the map.
        await page.waitForFunction(() => motionRadarTrace().some(event => event.stage === 'field_paint_recorded'),
          {timeout: 60000});
        await playButton('Play mosaic forward');
        await page.waitForFunction(() => {
          const events = motionRadarTrace();
          const painted = new Set(events.filter(event => event.stage === 'field_paint_recorded').map(event => event.details.token));
          return new Set(events.filter(event => event.stage === 'field_upload_requested' && painted.has(event.details.token))
            .map(event => event.details.display_time)).size >= 3;
        }, {timeout: 45000});
        report.scenarios.push('three distinct MRMS mosaics recorded in the map draw');

        await checkMapGestures(page, cdp, cursor);
      }
    } catch (error) {
      if (exerciseModes) {
        report.scenarioFailure = await page.evaluate(() => ({
          controls: Object.keys(globalThis.__hookechoUiTargets?.controls ?? {}),
          trace: globalThis.motionRadarTrace?.().slice(-30),
        }));
        await page.screenshot({path: path.join(output, 'scenario-failure.png')});
      }
      throw error;
    } finally {
      await context.close();
    }
  }
  // Finish collecting both speeds before enforcing the same limits on each trial.
  if (!missing && process.env.ENFORCE_GATES === '1') {
    const failures = [];
    for (const row of report.trials.filter(row => row.trial.startsWith('warm'))) {
      try {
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
      } catch (error) {
        failures.push(`${row.speed} fps ${row.trial}: ${error.message}`);
      }
    }
    assert.deepEqual(failures, []);
  }
} finally {
  await fs.writeFile(path.join(output, 'report.json'), JSON.stringify(report, null, 2));
  await browser.close();
}

async function waitForLinkedPlayback(page, linkStart) {
  await page.waitForFunction(since => {
    const recent = radarPaints().filter(frame => frame.drawn > since);
    return [0, 1].every(pane => new Set(recent.filter(scan => scan.pane === pane).map(scan => scan.object)).size >= 2);
  }, {timeout: 45000}, linkStart);
  report.scenarios.push('both linked panes advance through multiple painted volumes');
}

async function checkMapGestures(page, cdp, cursor) {
  const camera = () => page.evaluate(() => __hookechoMapTrace.frames.at(-1).slice(3, 6));
  const [zoomBeforeDrag, xBeforeDrag] = await camera();
  await page.mouse.move(cursor.x, cursor.y);
  await page.mouse.down();
  await page.mouse.move(cursor.x + 64, cursor.y + 18, {steps: 8});
  await page.waitForFunction(x => __hookechoMapTrace.frames.at(-1)[4] !== x,
    {timeout: 15000}, xBeforeDrag);
  await page.mouse.up();
  await cdp.send('Emulation.setTouchEmulationEnabled', {enabled: true, maxTouchPoints: 2});
  const fingers = spread => [{x: 1010 - spread, y: 405, id: 1}, {x: 1110 + spread, y: 405, id: 2}];
  await cdp.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: fingers(0).slice(0, 1)});
  await cdp.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: fingers(0)});
  for (const spread of [8, 20, 32]) {
    await cdp.send('Input.dispatchTouchEvent', {type: 'touchMove', touchPoints: fingers(spread)});
    await wait(100);
  }
  await page.waitForFunction(zoom => Math.abs(__hookechoMapTrace.frames.at(-1)[3] - zoom) > 0.01,
    {timeout: 15000}, zoomBeforeDrag);
  await cdp.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
  await cdp.send('Emulation.setTouchEmulationEnabled', {enabled: false});
  report.scenarios.push('drag and pinch move the map before release during playback');
}
