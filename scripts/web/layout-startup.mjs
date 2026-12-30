// Compare two optimized builds on the same machine. Use local servers with the
// same radar cache, and discard a warmup pair before alternating the order.
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import { installUiTargets } from './fixtures/ui.mjs';
import { fixtureRadar } from './fixtures/radar.mjs';

const offline = process.env.HOOKECHO_FIXTURE === '1';
const scene = offline
  ? '#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z'
  : '#goto=KFWS,-96.85,32.85,9,2019-10-21T02:17:28Z';
const urls = [process.env.HOOKECHO_REFERENCE_URL, process.env.HOOKECHO_BASE_URL];
assert(urls.every(Boolean), 'Set HOOKECHO_REFERENCE_URL and HOOKECHO_BASE_URL');
const pairs = Number(process.env.HOOKECHO_PAIRS ?? 6);
assert(Number.isInteger(pairs) && pairs > 0);
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'],
});
async function measure(base) {
  const context = await browser.createBrowserContext();
  try {
    const page = await context.newPage();
    await page.setViewport({ width: 1468, height: 1150 });
    await installUiTargets(page);
    await page.setBypassServiceWorker(true);
    await page.setCacheEnabled(false);
    await page.evaluateOnNewDocument((offline) => {
      localStorage.setItem(
        'hookecho-settings',
        JSON.stringify({
          setup_done: true,
          default_site: offline ? 'KDMX' : 'KFWS',
          ...(offline ? { radar_feed: 'ArchiveOnly' } : {}),
          seeded_workspaces: true,
          mute_alerts: true,
        }),
      );
      globalThis.__hookechoMapTraceEnabled = true;
      const timing = (globalThis.layoutStartup = {});
      function check() {
        const ui = globalThis.__hookechoUiTargets?.controls;
        if (!document.getElementById('boot') && ui?.['Edit top bar']) timing.toolbar ??= performance.now();
        if (timing.toolbar && ui?.['Scrub radar scans']) timing.timeline ??= performance.now();
        if (!timing.timeline) requestAnimationFrame(check);
      }
      requestAnimationFrame(check);
    }, offline);
    if (offline)
      await fixtureRadar(page, {
        loopFrames: true,
        vector: true,
        emptyOverlays: true,
        appOrigin: new URL(base).origin,
      });
    await page.goto(base + scene, {
      waitUntil: 'domcontentloaded',
    });
    await page.waitForFunction(
      () =>
        globalThis.layoutStartup.timeline &&
        performance.getEntriesByName('hookecho-first-weather-draw').length &&
        globalThis.__hookechoMapTrace?.costs?.length >= 30,
      { timeout: 60000 },
    );
    return await page.evaluate(async () => {
      // Read the trace only after measurement. Attribute each stage to the
      // first displayed sweep, excluding requests for the rest of the loop.
      const glue = performance
        .getEntriesByType('resource')
        .find((entry) => /\/dist\/hookecho-[a-f0-9]+\.js$/.test(new URL(entry.name).pathname));
      const breakdown = {};
      if (glue) {
        const { radar_trace } = await import(glue.name);
        const events = JSON.parse(radar_trace());
        const paint = events.find((e) => e.stage === 'paint_recorded');
        const scan = events.find(
          (e) => e.stage === 'upload_requested' && e.details.token === paint?.details.token,
        );
        if (scan && paint) {
          const stage = (name) =>
            events.find((e) => e.object === scan.object && e.stage === name)?.monotonic_ms;
          const request = stage('request_start');
          const download = stage('download_complete');
          if (request != null && download != null) {
            breakdown.fetch = download - request;
            breakdown.downloadToDraw = paint.monotonic_ms - download;
          }
        }
      }
      const { frames, costs } = globalThis.__hookechoMapTrace;
      const p95 = (rows, col) =>
        rows
          .slice(0, 30)
          .map((row) => row[col])
          .sort((a, b) => a - b)[28];
      const mark = (name) => performance.getEntriesByName('hookecho-' + name)[0].startTime;
      return {
        engine: mark('engine-ready') - mark('engine-start'),
        graphics: mark('started') - mark('initialized'),
        firstMap: mark('first-map-draw'),
        firstWeather: mark('first-weather-draw'),
        ...globalThis.layoutStartup,
        ...breakdown,
        vectorUploads: frames.slice(0, 30).reduce((sum, row) => sum + row[12], 0),
        labels95: p95(costs, 3),
        pane95: p95(costs, 4),
        prepare95: p95(frames, 15),
      };
    });
  } finally {
    await context.close();
  }
}
try {
  const samples = [[], []];
  for (let round = 0; round <= pairs; round++) {
    for (const i of round % 2 ? [1, 0] : [0, 1]) {
      const result = await measure(urls[i]);
      console.error(round, i, result);
      if (round) samples[i].push(result);
    }
  }
  const medians = samples.map((group) =>
    Object.fromEntries(
      Object.keys(group[0])
        .filter((key) => group.every((row) => Number.isFinite(row[key])))
        .map((key) => {
          const sorted = group.map((row) => row[key]).sort((a, b) => a - b);
          return [key, (sorted[Math.floor((pairs - 1) / 2)] + sorted[Math.floor(pairs / 2)]) / 2];
        }),
    ),
  );
  console.log(JSON.stringify({ browser: await browser.version(), scene, urls, medians, samples }, null, 2));
} finally {
  await browser.close();
}
