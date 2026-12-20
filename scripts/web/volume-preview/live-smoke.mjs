// Run against live.sh with Puppeteer installed. Optionally save the exact worker
// packet for a second reconstruction with scripts/checks/volume-preview.py.
import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import puppeteer from 'puppeteer';

const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_PATH,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'],
});
try {
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.setViewport({ width: 1392, height: 925 });
  const origin = process.env.HOOKECHO_LIVE_URL || 'http://127.0.0.1:4364/';
  await page.goto(origin + '#goto=KRTX,-122.965,45.535,9', { waitUntil: 'domcontentloaded' });
  await page.waitForFunction(() => !!window.__openStormVolume && !document.querySelector('#boot'));
  await page.evaluate(() => {
    const decode = window.__decodeVolume;
    window.__decodeVolume = (...args) => {
      const job = decode(...args);
      if (args[1] === 'measured-volume')
        job.then(
          (resp) => (window.packet = resp),
          () => {},
        );
      return job;
    };
    window.__openStormVolume('KRTX', -122.965, 45.535);
  });
  const f = await (await page.waitForSelector('#storm-volume iframe')).contentFrame();
  await f.waitForFunction(() => document.querySelector('#loading')?.hidden, { timeout: 100000 });
  const packet = Buffer.from(
    await page.evaluate(
      async () =>
        await new Promise((resolve) => {
          const reader = new FileReader();
          reader.onload = () => resolve(reader.result.split(',')[1]);
          reader.readAsDataURL(new Blob([window.packet]));
        }),
    ),
    'base64',
  );
  const end = packet.readUInt32LE() + 4;
  const meta = JSON.parse(packet.subarray(4, end));
  console.log(meta.object, meta.count, 'samples', meta.peak, 'dBZ');
  if (process.env.HOOKECHO_CAPTURE) {
    const dest = process.env.HOOKECHO_CAPTURE;
    mkdirSync(dest, { recursive: true });
    writeFileSync(dest + '/KRTX.json', packet.subarray(4, end));
    writeFileSync(dest + '/KRTX.bin', packet.subarray(end));
  }
  const text = (sel) => f.$eval(sel, (e) => e.textContent);
  assert.equal(await text('#dbz'), meta.peak.toFixed(1));
  await f.click('[data-view="slice"]');
  await f.click('[data-scale="2"]');
  // Simulate one upstream failure, retain the verified scan, then recover.
  await page.evaluate(() => {
    const host = document.querySelector('#storm-volume iframe').liveVolume;
    const read = host.read;
    host.read = () => {
      host.read = read;
      throw Error('Offline test');
    };
  });
  await f.click('#refresh');
  await f.waitForFunction(() => document.querySelector('#refresh').textContent === 'Retry');
  assert.match(await text('.archive'), /Refresh failed/);
  assert.equal(await text('#dbz'), meta.peak.toFixed(1));
  await f.click('#refresh');
  await f.waitForFunction(() => document.querySelector('#refresh').textContent === 'Refresh', {
    timeout: 100000,
  });
  assert.equal(await f.$eval('[data-view="slice"]', (e) => e.getAttribute('aria-pressed')), 'true');
  assert.equal(await f.$eval('[data-scale="2"]', (e) => e.getAttribute('aria-pressed')), 'true');
  await page.setViewport({ width: 393, height: 852 });
  await f.waitForFunction(() => innerWidth <= 393 && document.documentElement.scrollWidth <= innerWidth);
  await f.click('#back');
  await page.waitForFunction(() => !document.querySelector('#storm-volume'));
  assert.deepEqual(errors, []);
  console.log('Refresh, recovery, layout and return passed');
} finally {
  await browser.close();
}
