// Start the packaged executable on a temporary port outside the source tree.
import puppeteer from 'puppeteer';
import assert from 'node:assert/strict';
import { spawn, execFileSync } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, rm } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { checkPresenter } from './presenter-check.mjs';
let base;
const binary = resolve(process.env.HOOKECHO_BIN || 'target/debug/hookecho');
// The geometry assertions require factory defaults regardless of the operator's saved desks.
const profile = await mkdtemp(join(tmpdir(), 'hookecho-check-'));
const server = spawn(binary, ['--broadcast', '0'], {
  cwd: profile,
  env: { ...process.env, XDG_CONFIG_HOME: profile, APPDATA: profile, HOME: profile },
  stdio: ['ignore', 'pipe', 'inherit'],
});
let browser;
try {
  const [address] = await Promise.race([
    once(server.stdout, 'data'),
    once(server, 'exit').then(() => {
      throw Error('Test server exited');
    }),
  ]);
  base = new URL(address.toString().trim().split(' ').at(-1)).origin;
  assert.equal(new URL(base).hostname, '127.0.0.1');
  browser = await puppeteer.launch({
    args: ['--no-sandbox'],
    executablePath: process.env.CHROME_BIN ?? '/usr/bin/chromium',
  });
  await checkPresenter(browser, base);
  const monitor = await browser.newPage(),
    page = await browser.newPage(),
    errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  monitor.on('pageerror', (e) => errors.push(e.message));
  let archiveUrl;
  page.on('request', (request) => {
    const url = new URL(request.url());
    if (
      url.origin === base &&
      url.pathname === '/warnings' &&
      /^\d{13}$/.test(url.searchParams.get('time'))
    )
      archiveUrl = url.href;
  });
  const text = (selector) => page.$eval(selector, (e) => e.textContent);
  const ready = async (expected = 'Ready', retries = 2) => {
    await page.waitForFunction(
      () =>
        !document.querySelector('#take').disabled ||
        document.querySelector('#ready').textContent === 'Unavailable',
      { timeout: 70000 },
    );
    // The public archive sometimes stalls on connect. Exercise the same recovery
    // as the desk operator and require the real source to return before continuing.
    if (expected === 'Ready' && retries && (await text('#ready')) === 'Check source') {
      const reason = await text('#reason');
      console.log('Refreshing Preview:', reason);
      // The desk gives up after 5s to stay responsive, and closing the pending
      // browser request can also cancel the server fetch. Let a real archive
      // request finish before Refresh. Never fabricate or replace the response.
      if (archiveUrl && reason.includes('Warnings unavailable')) {
        const start = performance.now();
        try {
          const r = await fetch(archiveUrl, { signal: AbortSignal.timeout(30000) });
          await r.arrayBuffer();
          console.log('Archive retry', r.status, Math.round(performance.now() - start), 'ms');
        } catch (e) {
          console.log('Archive retry failed:', e.message);
        }
      }
      await page.click('#retry');
      return ready(expected, retries - 1);
    }
    assert.equal(await text('#ready'), expected, (await text('#reason')) || (await text('#wait')));
  };
  const click = async (id, expected) => {
    console.log(id);
    await page.click(id);
    await ready(expected);
  };
  const pixels = (id) =>
    page.$eval(id, (c) =>
      c
        .getContext('2d')
        .getImageData(0, 0, 1280, 720)
        .data.reduce((sum, v) => sum + v, 0),
    );
  await page.setViewport({ width: 1468, height: 1050 });
  await page.goto(base);
  // Wait for both initial shots before Refresh can supersede the opening cue.
  await page.waitForFunction(
    () =>
      document.querySelector('#list button') ||
      document.querySelector('#ready').textContent === 'Unavailable',
    { timeout: 90000 },
  );
  await ready();
  await page.waitForSelector('#list button');
  assert.match(await text('#events'), /Tornado Warning/);
  assert.match(await text('#gm'), /Reflectivity/);
  const first = await pixels('#pg');
  const widthOf = (id) => page.$eval(id, (el) => el.offsetWidth);
  assert.ok((await widthOf('#pv')) > 1.9 * (await widthOf('#pg')));
  await click('[data-layout=director]');
  assert.ok(Math.abs((await widthOf('#pv')) - (await widthOf('#pg'))) <= 1);
  await click('[data-layout=presenter]');
  await page.click('#setup');
  assert.equal(await page.$eval('#address', (el) => el.value), base + '/program');
  assert.equal(await text('#obsState'), 'Output off');
  await page.keyboard.press('Escape');
  assert.equal(await pixels('#pg'), first);
  await click('#library');
  await click('#list .later');
  await click('#cue');
  assert.match(await text('#pm'), /velocity/i);
  await click('#cue');
  assert.match(await text('#pm'), /Reflectivity/);
  await click('#list .later');
  await click('#list .card:nth-child(2) .shot');
  await click('#library');
  assert.equal(await pixels('#pg'), first);
  await page.click('#run');
  await page.waitForFunction(() => document.querySelector('#run').textContent === 'Stop shots', {
    timeout: 30000,
  });
  assert.equal(await page.$eval('#editDesk', (e) => e.disabled), true);
  await page.click('#run');
  await page.waitForSelector('#editDesk:enabled');
  const box = await page.$eval('#pv', (c) => {
    const r = c.getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  });
  const preview = await pixels('#pv');
  await page.mouse.move(box.x, box.y);
  await page.mouse.down();
  await page.mouse.move(box.x + 60, box.y, { steps: 6 });
  const shift = await page.$eval(
    '#pv',
    (c) => c.getBoundingClientRect().left - c.parentElement.getBoundingClientRect().left,
  );
  assert.ok(Math.abs(shift - 60) < 1, 'Pan follows the pointer');
  await page.mouse.up();
  await ready();
  assert.notEqual(await pixels('#pv'), preview);
  assert.equal(await pixels('#pg'), first);
  await page.click('[data-tool=pen]');
  await page.mouse.move(box.x, box.y);
  await page.mouse.down();
  await page.keyboard.press('c');
  await page.mouse.move(box.x + 30, box.y + 50, { steps: 4 });
  await page.mouse.up();
  await click('#clear');
  const clean = await pixels('#pv');
  for (const tool of ['circle', 'arrow', 'path']) {
    await page.click('[data-tool=' + tool + ']');
    await page.mouse.move(box.x, box.y);
    await page.mouse.down();
    await page.mouse.move(box.x + 50, box.y + 40, { steps: 6 });
    await page.mouse.up();
    assert.notEqual(await pixels('#pv'), clean);
    assert.equal(await pixels('#pg'), first);
    if (tool === 'path') {
      const marked = await pixels('#pv');
      await click('#save');
      await click('#clear');
      await click('#list .card:last-child .shot');
      assert.equal(await pixels('#pv'), marked);
      await click('#list .card:last-child .remove');
    }
    await click('#undo');
    assert.equal(await pixels('#pv'), clean);
  }
  await click('[data-tab=radar]');
  await click('#compare');
  assert.match(await text('#pm'), /CC/);
  assert.equal(await pixels('#pg'), first);
  await click('#take');
  assert.notEqual(await pixels('#pg'), first);
  await click('#back');
  assert.equal(await pixels('#pg'), first);
  await click('#volume');
  assert.match(await text('#pm'), /Storm volume/);
  await page.select('#view', 'slice');
  await ready();
  assert.match(await text('#pm'), /Vertical slice/);
  await click('#take');
  await click('#safe');
  assert.match(await text('#gm'), /Standby/);
  await click('#back');
  assert.match(await text('#gm'), /Vertical slice/);
  await click('#list button');
  await click('#take');
  await page.click('#arm');
  await monitor.goto(base + '/program');
  await page.waitForFunction(
    () => document.querySelector('#output').textContent === 'Feed connected',
  );
  assert.equal(await monitor.$$eval('button,input,textarea', (els) => els.length), 0);
  assert.equal(
    await page.evaluate(
      async () =>
        (await fetch('/arm', { method: 'POST', headers: { 'X-Director': 'second' } })).status,
    ),
    409,
  );
  await page.click('#arm');
  await page.waitForFunction(() => document.querySelector('#output').textContent === 'Local only');
  assert.equal((await fetch(base + '/frame')).status, 204);
  console.log('Moore');
  await click('[data-tab=radar]');
  await page.select('#scenario', 'moore');
  await ready();
  assert.match(await text('#pm'), /KTLX/);
  await click('#next');
  await click('#prev');
  await click('[data-tab=warnings]');
  await click('#events button');
  await click('#frame');
  await click('#diagnose');
  assert.match(await text('#pm'), /velocity.*CC/i);
  await click('#storm');
  assert.equal(
    await page.$eval('[data-tool=path]', (el) => el.getAttribute('aria-pressed')),
    'true',
  );
  await click('[data-tab=settings]');
  await page.select('#bindings select', 'safe');
  await page.click('#pv');
  await page.keyboard.down('Shift');
  await page.keyboard.press('Digit1');
  await page.keyboard.up('Shift');
  assert.match(await text('#gm'), /Standby/);
  await click('#resetKeys');
  await click('#back');
  await click('[data-product=REF]');
  await click('[data-tab=radar]');
  await click('#compare');
  await click('[data-tab=warnings]');
  await page.click('[data-tool=probe]');
  await page.click('#pv');
  assert.match(await text('#message'), /REF/);
  for (const width of [1468, 1150, 820, 390]) {
    await page.setViewport({ width, height: 980 });
    const overflow = await page.evaluate(() =>
      [document.documentElement, ...document.querySelectorAll('article,.line,button')]
        .filter((e) => e.scrollWidth > e.clientWidth + 2)
        .map((e) => [e.tagName, e.id, e.scrollWidth - e.clientWidth]),
    );
    assert.deepEqual(overflow, [], String(width));
  }
  await page.click('[data-tab=media]');
  await page.type('[aria-label="Video 1 URL"]', 'https://example.invalid/camera.mp4');
  await page.click('#connect');
  await page.waitForFunction(() =>
    document.querySelector('#message').textContent.includes('approved HTTPS'),
  );
  await page.setRequestInterception(true);
  let failingPath = '/warnings?';
  const failSource = (r) => (r.url().includes(failingPath) ? r.abort() : r.continue());
  page.on('request', failSource);
  const before = await pixels('#pg');
  await click('[data-product=VEL]', 'Check source');
  assert.match(await text('#events'), /Warning data unavailable/);
  assert.equal(await text('#count'), '—');
  assert.equal(await pixels('#pg'), before);
  failingPath = '/data?';
  await page.click('[data-product=ZDR]');
  await page.waitForFunction(() => document.querySelector('#ready').textContent === 'Unavailable');
  assert.equal(await pixels('#pg'), before);
  assert.equal(await page.$eval('#take', (e) => e.disabled), true);
  page.off('request', failSource);
  await page.setRequestInterception(false);
  await page.setViewport({ width: 1468, height: 1050 });
  assert.equal(await page.$eval('#issue', (el) => el.hidden), false);
  await click('#retry');
  assert.match(await text('#pm'), /Differential reflectivity/i);
  // Launch Studio in a new document, just as the desktop action does.
  await page.goto('about:blank');
  await page.goto(base + '/#site=KFWS&scan=KFWS20191021_021306_V06&product=REF&tilt=0');
  await ready();
  await page.waitForSelector('[data-layout=presenter][aria-pressed=true].on');
  assert.equal(await page.$eval('#scenario', (el) => el.value), 'studio');
  assert.match(await text('#pm'), /KFWS.*Reflectivity/);
  assert.match(await text('#gm'), /Standby/);
  assert.equal(await text('#output'), 'Local only');
  await click('#take');
  // Exercise camera playback and clearance withdrawal without contacting a remote camera.
  if (process.env.HOOKECHO_TEST_VIDEO) {
    const video = execFileSync(
      'ffmpeg',
      [
        '-loglevel',
        'error',
        '-f',
        'lavfi',
        '-i',
        'testsrc2=size=320x180:rate=10:duration=40',
        '-c:v',
        'libvpx',
        '-deadline',
        'realtime',
        '-f',
        'webm',
        'pipe:1',
      ],
      { maxBuffer: 8 * 1024 * 1024 },
    );
    await page.setRequestInterception(true);
    const intercept = (r) =>
      r.url() === 'https://example.invalid/test.webm'
        ? r.respond({
            status: 200,
            contentType: 'video/webm',
            headers: { 'Access-Control-Allow-Origin': '*' },
            body: video,
          })
        : r.continue();
    page.on('request', intercept);
    await page.click('[data-tab=media]');
    await page.type('[aria-label="Video 1 URL"]', 'https://example.invalid/test.webm');
    await page.type('[aria-label="Credit 1"]', 'Test pattern');
    await page.click('#feeds input[type=checkbox]');
    const mapOnly = await pixels('#pg');
    await page.click('#connect');
    await page.waitForFunction(() => !document.querySelector('#connect').disabled);
    await ready();
    assert.equal(await pixels('#pg'), mapOnly);
    await page.click('#arm');
    await page.waitForFunction(
      () => document.querySelector('#output').textContent === 'Feed connected',
    );
    const jpeg = async () => {
      const response = await fetch(base + '/frame');
      assert.equal(response.status, 200);
      return Buffer.from(await response.arrayBuffer());
    };
    const heldMap = await jpeg();
    await click('#take');
    assert.notEqual(await pixels('#pg'), mapOnly);
    const waitForFrame = async (accept) => {
      const until = performance.now() + 4000;
      do {
        await new Promise((resolve) => setTimeout(resolve, 100));
        const current = await jpeg();
        if (accept(current)) return current;
      } while (performance.now() < until);
      assert.fail('Program feed did not update after camera change');
    };
    const firstFrame = await waitForFrame((b) => !b.equals(heldMap));
    await waitForFrame((b) => !b.equals(firstFrame) && !b.equals(heldMap));
    await page.click('#feeds input[type=checkbox]');
    await page.waitForFunction(() =>
      document.querySelector('#message').textContent.includes('Program returned'),
    );
    assert.equal(await pixels('#pg'), mapOnly);
    await waitForFrame((b) => b.equals(heldMap));
    await page.click('#arm');
    await page.waitForSelector('#arm:enabled:not(.on)');
    page.off('request', intercept);
    await page.setRequestInterception(false);
    console.log('Camera cue, cut and rights withdrawal passed.');
  }
  await page.click('#arm');
  await page.waitForFunction(
    () => document.querySelector('#output').textContent === 'Feed connected',
  );
  await page.close();
  await monitor.waitForFunction(async () => (await fetch('/frame')).status === 204, {
    timeout: 12000,
    polling: 300,
  });
  const invalid = await browser.newPage();
  await invalid.goto(base + '/#site=KTLX&scan=KFWS20191021_021306_V06&product=REF&tilt=0');
  await invalid.waitForFunction(
    () => document.querySelector('#ready').textContent === 'Unavailable',
  );
  assert.equal(await invalid.$eval('#take', (el) => el.disabled), true);
  assert.match(await invalid.$eval('#gm', (el) => el.textContent), /Standby/);
  assert.deepEqual(errors, []);
  console.log(
    'Broadcast desk, warning focus, comparison, volume, slice, cut/return, slate, feed, lock, replay, dimensions, handoff, pan, lost operator and failure isolation passed.',
  );
} finally {
  await browser?.close();
  server.kill();
  await rm(profile, { recursive: true, force: true, maxRetries: 3 });
}
