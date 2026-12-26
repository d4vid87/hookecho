// Feed the real Moore grid twice with simulated acquisition times to exercise
// the live iframe protocol, not to validate the evolution of a storm.
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';

const base = process.env.HOOKECHO_PREVIEW_URL ?? 'http://127.0.0.1:4363/';
const browser = await puppeteer.launch({args:['--no-sandbox'], executablePath:process.env.CHROME_PATH});
try {
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', e => errors.push(String(e)));
  await page.goto(new URL('KTLX.json', base).href);
  await page.evaluate(async () => {
    const original = await (await fetch('KTLX.json')).json();
    const raw = new Uint8Array(await (await fetch('KTLX.bin')).arrayBuffer());
    let shift = 0;
    const iframe = document.createElement('iframe');
    iframe.width = '1100';
    iframe.height = '750';
    iframe.liveVolume = {
      station:original.station, lon:original.lon, lat:original.lat, close() {}, cancel() {},
      read() {
        const meta = {...original, map:[original.lon, original.lat], object:'KTLX-test-'+shift,
          cuts: original.cuts.map(([i, a, b]) => [i, a + shift, b + shift]),
          first:original.first+shift, last:original.last+shift, completeMs:original.last+shift};
        const header = new TextEncoder().encode(JSON.stringify(meta));
        const packet = new Uint8Array(4+header.length+raw.length);
        new DataView(packet.buffer).setUint32(0, header.length, true);
        packet.set(header, 4);
        packet.set(raw, 4+header.length);
        shift += 300000;
        return packet;
      },
    };
    iframe.src = './index.html?live';
    document.body.replaceChildren(iframe);
  });
  const view = await page.waitForFrame(f => f.url().endsWith('?live'));
  await view.waitForFunction(() => document.querySelector('#history')?.textContent.includes('1 scan'), {timeout: 8000});
  assert.equal(await view.$eval('#replay', el => el.disabled), true);
  const time = () => view.$eval('#period', el => el.textContent);
  const earlier = await time();
  await view.click('#refresh');
  await view.waitForSelector('#replay:enabled', {timeout:5000});
  const latest = await time();
  assert.notEqual(earlier,latest);
  await view.click('#replay');
  await view.waitForFunction(t => document.querySelector('#period').textContent === t, {timeout:5000},earlier);
  assert.match(await view.$eval('#history', el => el.textContent), /Replay 1/);
  await view.click('#replay');
  assert.equal(await time(),latest);
  assert.deepEqual(errors, []);
  console.log('Loop enabled on receipt of a second scan, played the old scan and returned to latest.');
} finally {
  await browser.close();
}
