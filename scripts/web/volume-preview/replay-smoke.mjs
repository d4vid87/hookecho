// Feed the real Moore grid twice with simulated acquisition times to exercise
// the live iframe protocol, not to validate the evolution of a storm.
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';

const base = process.env.HOOKECHO_PREVIEW_URL ?? 'http://127.0.0.1:4363/';
const browser = await puppeteer.launch({ args: ['--no-sandbox'], executablePath: process.env.CHROME_PATH });
try {
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  // Observe the projected compass positions independently of imagery and font loading.
  await page.evaluateOnNewDocument(() => {
    const proto = CanvasRenderingContext2D.prototype;
    const strokeText = proto.strokeText;
    proto.strokeText = function (label, x, y, ...args) {
      if (this.canvas.id === 'scene' && /^(NORTH|SOUTH|EAST|WEST)$/.test(label))
        this.canvas.compass[label] = [x, y];
      return strokeText.call(this, label, x, y, ...args);
    };
    const clearRect = proto.clearRect;
    proto.clearRect = function (...args) {
      if (this.canvas.id === 'scene') this.canvas.compass = {};
      return clearRect.apply(this, args);
    };
  });
  await page.goto(new URL('KTLX.json', base).href);
  await page.evaluate(async () => {
    const original = await (await fetch('KTLX.json')).json();
    const raw = new Uint8Array(await (await fetch('KTLX.bin')).arrayBuffer());
    let shift = 0;
    const iframe = document.createElement('iframe');
    iframe.width = '1100';
    iframe.height = '750';
    iframe.liveVolume = {
      station: original.station,
      lon: original.lon,
      lat: original.lat,
      close() {},
      cancel() {},
      read() {
        const meta = {
          ...original,
          map: [original.lon, original.lat],
          object: 'KTLX-test-' + shift,
          cuts: original.cuts.map(([i, a, b]) => [i, a + shift, b + shift]),
          first: original.first + shift,
          last: original.last + shift,
          completeMs: original.last + shift,
        };
        const header = new TextEncoder().encode(JSON.stringify(meta));
        const packet = new Uint8Array(4 + header.length + raw.length);
        new DataView(packet.buffer).setUint32(0, header.length, true);
        packet.set(header, 4);
        packet.set(raw, 4 + header.length);
        shift += 300000;
        return packet;
      },
    };
    iframe.src = './index.html?live';
    document.body.replaceChildren(iframe);
  });
  const view = await page.waitForFrame((f) => f.url().endsWith('?live'));
  await view.waitForFunction(() => document.querySelector('#history')?.textContent.includes('1 scan'), {
    timeout: 8000,
  });
  assert.equal(await view.$eval('#replay', (el) => el.disabled), true);
  const frame = (viewer) =>
    viewer.$eval('#scene', async (canvas) => {
      await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
      return canvas.compass;
    });
  const opening = await frame(view);
  assert.equal(Object.keys(opening).length, 4);
  await view.click('#reset');
  assert.deepEqual(await frame(view), opening, 'Live 3D should open at Fit');
  await view.click('#peak');
  assert.notDeepEqual(await frame(view), opening, 'Peak should focus the storm');
  await view.click('#reset');
  assert.deepEqual(await frame(view), opening, 'Fit should restore the opening view');
  await view.click('[data-view="top"]');
  await view.click('[data-view="3d"]');
  assert.deepEqual(await frame(view), opening, 'Returning to 3D should not zoom to Peak');
  const time = () => view.$eval('#period', (el) => el.textContent);
  const earlier = await time();
  await view.click('#refresh');
  await view.waitForSelector('#replay:enabled', { timeout: 5000 });
  const latest = await time();
  assert.notEqual(earlier, latest);
  await view.click('#first');
  assert.equal(await time(), earlier);
  await view.click('#next');
  assert.equal(await time(), latest);
  await view.click('#prev');
  assert.equal(await time(), earlier);
  await view.click('#last');
  assert.equal(await time(), latest);
  await view.click('#replay');
  await view.waitForFunction(
    (t) => document.querySelector('#period').textContent === t,
    { timeout: 5000 },
    earlier,
  );
  assert.match(await view.$eval('#history', (el) => el.textContent), /Replay 1/);
  await view.click('#replay');
  assert.equal(await time(), latest);
  // An archive opened in a background tab should load once when visible.
  const other = await browser.newPage();
  await other.bringToFront();
  await page.waitForFunction(() => document.hidden, { polling: 100 });
  await page.evaluate(() => {
    const iframe = document.querySelector('iframe');
    iframe.liveVolume.archive = 'KTLX-test-600000';
    iframe.src = './index.html?live&archive';
  });
  const archive = await page.waitForFrame((f) => f.url().endsWith('?live&archive'));
  await archive.waitForFunction(() => document.body?.classList.contains('live'), { polling: 100 });
  assert.equal(await archive.$eval('#loading', (el) => el.hidden), false);
  await page.bringToFront();
  await archive.waitForFunction(() => document.querySelector('#loading').hidden);
  assert.equal(await archive.$eval('#station', (el) => el.title), 'KTLX-test-600000');
  const archived = await frame(archive);
  await archive.click('#reset');
  assert.deepEqual(archived, opening, 'Archive 3D should open like live 3D');
  assert.deepEqual(await frame(archive), archived, 'Archive 3D should open at Fit');
  await other.close();
  await page.evaluate(() => {
    const iframe = document.querySelector('iframe');
    iframe.liveVolume.options = { span: 20 };
    iframe.liveVolume.archive = 'KTLX-test-900000';
    iframe.src = './index.html?live&area';
  });
  const area = await page.waitForFrame((f) => f.url().endsWith('?live&area'));
  await area.waitForFunction(() => document.querySelector('#date')?.textContent.includes('20 km square'));
  assert.notDeepEqual(await frame(area), opening, 'Draw 3D area should still frame the selection');
  await area.click('#reset');
  assert.deepEqual(await frame(area), opening);
  await area.click('#editVolume');
  await area.waitForSelector('#volumeWorkspace #scene', { visible: true });
  await area.click('#volumeDone');
  await area.waitForSelector('#volumeWorkspace:not(.wf-edit) #scene', { visible: true });
  await area.click('#flexlayout-tabbutton-trends');
  await area.waitForSelector('#volumeWorkspace #trends:not([hidden])', { visible: true, timeout: 4000 });
  await area.click('#trendClose');
  await area.waitForSelector('#volumeWorkspace aside', { visible: true, timeout: 4000 });
  await area.click('#editVolume');
  await area.click('#volumeDefault');
  await area.click('#volumeDone');
  await area.waitForSelector('main #scene', { visible: true });
  assert.deepEqual(errors, []);
  console.log('Loop enabled on receipt of a second scan, played the old scan and returned to latest.');
} finally {
  await browser.close();
}
