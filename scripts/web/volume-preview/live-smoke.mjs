// Run against live.sh with Puppeteer installed. Optionally save the exact worker
// packet for a second reconstruction with scripts/checks/volume-preview.py.
import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import puppeteer from 'puppeteer';
import { installUiTargets, targetPoint } from '../fixtures/ui.mjs';

const phone = process.env.PHONE === '1';
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_PATH,
  args: [
    ...(phone ? ['--force-device-scale-factor=2'] : []),
    ...(process.env.FORCE_SOFTWARE_GPU ? ['--enable-unsafe-webgpu'] : []),
    '--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader'],
});
try {
  const page = await browser.newPage();
  const errors = [];
  await installUiTargets(page);
  await page.evaluateOnNewDocument(() => {
    if (window !== window.top || !/^https?:$/.test(location.protocol)) return;
    localStorage.setItem('hookecho-settings', JSON.stringify({
      setup_done: true, seeded_workspaces: true, default_site: 'KRTX', radar_workspace: true, mute_alerts: true,
    }));
  });
  page.on('console', msg => {
    if (msg.text().includes('gpu: ') || msg.text().includes('Storm volume:')) console.log(msg.text());
  });
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.setViewport(phone ? { width: 393, height: 852, deviceScaleFactor: 2, isMobile: true, hasTouch: true }
    : { width: 1392, height: 925 });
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
  });
  const { x, y } = await targetPoint(page, phone ? '3D view' : '3D map');
  const started = performance.now();
  if (phone) await page.touchscreen.tap(x, y);
  else await page.mouse.click(x, y);
  const f = await (await page.waitForSelector('#storm-volume iframe')).contentFrame();
  await f.waitForFunction(() => document.querySelector('#loading')?.hidden, { timeout: 100000 });
  await f.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
  console.log('3D to first draw ms', Math.round(performance.now() - started),
    'page JS heap MiB', Math.round((await page.metrics()).JSHeapUsedSize / 1048576));
  if (process.env.VOLUME_SCREENSHOT) await page.screenshot({path: process.env.VOLUME_SCREENSHOT});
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
  assert.match(await text('#hint'), /^Lit volume/);
  assert.equal(await f.$eval('#mode', (el) => el.value), 'lit');
  assert.equal(await f.$eval('#product', (el) => el.value), 'ref');
  assert.equal(await f.$eval('#views [aria-pressed=true]', (el) => el.dataset.view), '3d');
  assert.equal(await f.$eval('#scales [aria-pressed=true]', (el) => el.dataset.scale), '1');
  await f.waitForSelector('#trendOpen', {visible: true, timeout: 5000});
  assert.equal(await f.$eval('#basemap', (el) => el.value), 'radar');
  assert.equal(await f.$eval('#scene', (el) => el.dataset.basemap), 'obsidian');
  for (const id of ['footprint', 'grid', 'towns', 'roads', 'warnings', 'radarSite', 'tracks'])
    assert.equal(await f.$eval('#' + id, (el) => el.checked), true);
  assert.equal(await text('#dbz'), meta.peak.toFixed(1));
  assert.equal(meta.station, 'KRTX');
  const peak = packet.subarray(end);
  let offset = 0;
  while (offset < peak.length && peak.readFloatLE(offset + 4) !== meta.peak) offset += 32;
  const time = new Date(meta.first + peak.readUInt32LE(offset + 24)).toISOString().slice(11, 19);
  assert.equal(await text('#time'), time);
  assert((await text('#source')).includes(peak[offset + 30] + ' · ' + peak.readUInt16LE(offset + 28)));
  assert((await text('#source')).includes(peak.readFloatLE(offset + 16).toFixed(3) + ' km'));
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
  if (!phone) await page.setViewport({ width: 393, height: 852 });
  await f.waitForFunction(() => innerWidth <= 393 && document.documentElement.scrollWidth <= innerWidth);
  await f.click('#back');
  await page.waitForFunction(() => !document.querySelector('#storm-volume'));
  if (!phone) await page.setViewport({ width: 1392, height: 925 });
  const [volume, profile, camera] = await Promise.all(
    ['Live storm volume', 'Storm profile', 'Expand 3D controls'].map(name => targetPoint(page, name)),
  );
  assert(volume.x < profile.x && profile.x < camera.x);
  assert(Math.abs(volume.y - profile.y) < 2 && Math.abs(volume.y - camera.y) < 2);
  const activate = ({ x, y }) => phone ? page.touchscreen.tap(x, y) : page.mouse.click(x, y);
  // New egui areas report their measuring pass before the final bottom anchor.
  const tap = async name => {
    await targetPoint(page, name);
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    await activate(await targetPoint(page, name));
  };
  await tap('Expand 3D controls');
  await targetPoint(page, 'Map tilt');
  await tap('Collapse 3D controls');
  await tap('Storm profile');
  await targetPoint(page, 'Storm profile at map center');
  await tap('Back to 3D controls');
  await tap('Live storm volume');
  await page.waitForSelector('#storm-volume iframe');
  assert.deepEqual(errors, []);
  console.log('Refresh, recovery, layout and 3D dock navigation passed');
} finally {
  await browser.close();
}
