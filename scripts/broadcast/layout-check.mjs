// Exercise two packaged desks with the same isolated profile and a local clean feed.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import puppeteer from 'puppeteer';
import { midnight } from './layout.mjs';

const root = await mkdtemp(join(tmpdir(), 'hookecho-layout-'));
const children = [],
  errors = [];
async function start() {
  const child = spawn(
    resolve(process.env.HOOKECHO_BIN || 'target/debug/hookecho'),
    ['--broadcast', '0'],
    {
      cwd: root,
      env: { ...process.env, HOME: root, XDG_CONFIG_HOME: root, APPDATA: root },
      stdio: ['ignore', 'pipe', 'inherit'],
    },
  );
  children.push(child);
  const [line] = await Promise.race([
    once(child.stdout, 'data'),
    once(child, 'exit').then(() => {
      throw Error('Packaged desk exited before listening');
    }),
  ]);
  return new URL(line.toString().trim().split(' ').at(-1)).origin;
}
const browser = await puppeteer.launch({
  args: [
    '--no-sandbox',
    '--disable-background-timer-throttling',
    '--disable-renderer-backgrounding',
    '--disable-backgrounding-occluded-windows',
  ],
  executablePath: process.env.CHROME_BIN || '/usr/bin/chromium',
});
const holdDirector = new WeakSet();
async function open(base) {
  const page = await browser.newPage();
  page.on('pageerror', (e) => {
    errors.push(e.message);
    console.error(e.message);
  });
  page.setDefaultTimeout(10000);
  await page.setViewport({ width: 1468, height: 1100 });
  await page.evaluateOnNewDocument(() => {
    Date.now = () => Date.parse('2026-07-02T18:00:00Z');
  });
  await page.setRequestInterception(true);
  const meta = {
    time: Date.parse('2019-10-21T02:17:28Z'),
    lat: 32.57,
    lon: -97.3,
    az: 1,
    gates: 4,
    offset: 0,
    step: 100,
    lo: -60,
    hi: 60,
    angles: [0.5],
    elev: 0.5,
    tz: 'America/Chicago',
  };
  page.on('request', (r) => {
    if (r.url() === base + '/layouts?mode=director' && holdDirector.delete(page)) return;
    const { pathname } = new URL(r.url());
    if (pathname === '/scans') return r.respond({ body: '["KFWS20191021_021306_V06"]' });
    if (pathname === '/data')
      return r.respond({
        body: Buffer.concat([
          Buffer.from(JSON.stringify({ meta, size: 4 }) + '\n'),
          Buffer.from([190, 130, 140, 150]),
        ]),
      });
    if (pathname.startsWith('/tile/')) return r.respond({ body: Buffer.alloc(0) });
    if (pathname === '/warnings') return r.respond({ body: '{"features":[]}' });
    return r.continue();
  });
  await page.goto(base);
  await page.waitForSelector('#list .shot');
  await page.waitForSelector('#editDesk:enabled');
  return page;
}
const save = async (p, name) => {
  await p.click('#saveDesk');
  if (name) {
    await p.waitForSelector('#nameDesk[open]');
    await p.type('#deskName', name);
    await p.click('#nameSave');
  }
  await p.waitForSelector('#deskEditor[hidden]');
};
const exportLayout = (page) =>
  page.evaluate(async () => {
    let blob;
    const original = HTMLAnchorElement.prototype.click;
    HTMLAnchorElement.prototype.click = function () {
      blob = fetch(this.href).then((r) => r.json());
    };
    try {
      document.querySelectorAll('#deskOptions button')[1].click();
      return await blob;
    } finally {
      HTMLAnchorElement.prototype.click = original;
    }
  });
try {
  const [base, other] = await Promise.all([start(), start()]);
  const page = await open(base),
    stale = await open(other),
    feed = await browser.newPage();
  const click = (selector) => page.click(selector);
  const section = (id) => click('[data-section=' + id + ']');
  await page.bringToFront();
  assert.equal(await page.$eval('#arm', (b) => b.textContent), 'Arm output');
  assert.equal(await page.$eval('#deskEditor', (e) => e.hidden), true);
  assert.equal(
    await page.$eval('[data-layout=presenter]', (e) => e.getAttribute('aria-pressed')),
    'true',
  );
  // Verify that the packaged desk serves the updated operator stylesheet.
  assert.ok(
    await page.$eval('[data-layout=presenter]', (button) =>
      parseFloat(getComputedStyle(button).borderTopLeftRadius) >= button.offsetHeight / 2,
    ),
    'The Presenter selector should have rounded ends',
  );
  // Test the packaged store independently of the browser's import validation.
  for (const sizes of [
    { products: { width: 19, height: 0 } },
    { shots: { width: 100, height: 1201 } },
    { unknown: { width: 100, height: 48 } },
    { tools: { width: 50, height: 0, url: 'private' } },
  ]) {
    const status = await page.evaluate(
      async (layout) => {
        const response = await fetch('/layouts?mode=presenter', {
          method: 'POST',
          headers: { 'X-HookEcho-Layout': '1', 'Content-Type': 'application/json' },
          body: JSON.stringify({ revision: 0, active: 0, presets: [{ name: 'Invalid', layout }] }),
        });
        return response.status;
      },
      { ...midnight(), sizes },
    );
    assert.equal(status, 400, JSON.stringify(sizes));
  }
  // Private React inputs must stay mounted when their groups move between docks.
  await click('#library');
  await page.type('#private', 'Cue storm track');
  await click('#library');
  await click('[data-tab=media]');
  await page.type('[aria-label="Credit 1"]', 'Desk camera');
  await click('[data-tab=warnings]');
  // A focused layout control must not invoke the global Take shortcut.
  const before = await page.$eval('#pg', (c) => c.toDataURL());
  await page.focus('#editDesk');
  await page.keyboard.press('Space');
  await page.waitForSelector('#deskEditor:not([hidden])');
  assert.equal(await page.$eval('#savedDesk', (e) => e.selectedOptions[0].textContent), 'Midnight');
  assert.equal(await page.$eval('#arm', (e) => e.inert), true);
  await page.keyboard.down('Shift');
  await page.keyboard.press('Digit9');
  await page.keyboard.up('Shift');
  await page.keyboard.press('Escape');
  assert.ok(
    (await page.$eval('#pg', (c) => c.toDataURL())) === before,
    'A layout shortcut triggered Take or Standby',
  );
  await feed.goto(base + '/program');
  const standby = await feed.$eval('canvas', (c) => c.toDataURL());
  await click('#arm');
  await page.bringToFront();

  const connected = () =>
    page.waitForFunction(() => document.querySelector('#output').textContent === 'Feed connected');
  await connected();
  const capture = (p, sel) => p.$eval(sel, (c) => [c.width, c.height, c.toDataURL()]);
  const held = await capture(page, '#pg'),
    clean = await capture(feed, 'canvas');
  assert.deepEqual(clean.slice(0, 2), [1280, 720]);
  assert.equal(await feed.$$eval('input,button,select', (x) => x.length), 0);
  const verify = async () => {
    assert.ok(
      JSON.stringify(await capture(page, '#pg')) === JSON.stringify(held),
      'Program changed',
    );
    assert.ok(
      JSON.stringify(await capture(feed, 'canvas')) === JSON.stringify(clean),
      'Clean feed changed',
    );
    await connected();
  };
  // Direct manipulation uses the real controls as targets, without operating them.
  await page.setViewport({ width: 1468, height: 1500 });
  const center = async (selector) => {
    const { x, y, width, height } = await (await page.$(selector)).boundingBox();
    return [x + width / 2, y + height / 2];
  };
  const drag = async (from, to) => {
    const [x, y] = await center(from);
    const [left, top] = typeof to === 'string' ? await center(to) : [x + to[0], y + to[1]];
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(left, top, { steps: 6 });
    await page.mouse.up();
  };
  await click('#editDesk');
  await page.waitForSelector('#broadcastWorkspace .flexlayout__row > .flexlayout__splitter_horz');
  const oldWidth = (await (await page.$('#pv')).boundingBox()).width;
  await drag('#broadcastWorkspace .flexlayout__row > .flexlayout__splitter_horz', [-100, 0]);
  assert.ok((await (await page.$('#pv')).boundingBox()).width < oldWidth - 60);
  await verify();
  await click('#undoDesk');
  const tabButton = name => '#broadcastWorkspace .flexlayout__tab_button[aria-label="' + name + '"]';
  await drag(tabButton('Products'), tabButton('Playback'));
  await page.waitForSelector('.flexlayout__tabset:has([aria-label="Playback"]):has([aria-label="Products"])', { timeout: 5000 });
  await page.waitForSelector('#undoDesk:enabled');
  await click('#undoDesk');
  await verify();
  await section('monitors');
  await drag('#pv', '#pg');
  await page.waitForSelector('.screens.reversed');
  await drag('.preview .deskCorner', [120, 0]);
  assert.ok(await page.$eval('#deskShare', (e) => +e.value < 65));
  await click('#resetDesk');
  await click('[data-group=products] .deskGrip');
  await page.$eval('.deskInspector input', (e) => (e.value = '50'));
  await click('.deskInspector .primary');
  await click('[data-group=tools] .deskGrip');
  await page.$eval('.deskInspector input', (e) => (e.value = '50'));
  await click('.deskInspector .primary');
  const row = await page.$$eval('#previewDock .deskTile', (items) =>
    items.map((el) => el.offsetTop),
  );
  assert.equal(row[0], row[1], 'Two half-width groups should share a row');
  await click('#resetDesk');
  await drag('[data-tool=pen]', '[data-tool=pan]');
  await page.waitForSelector('#tools [data-tool=pen]:first-child');
  await drag('[data-product=VEL]', '[data-product=REF]');
  await page.waitForSelector('#products [data-product=VEL]:first-child');
  await drag('[data-tab=graphics]', '[data-group=extra]');
  await page.waitForSelector('#extraGroup #graphics:not([hidden])');
  await drag('[data-group=playback] .deskGrip', '#pg');
  await page.waitForSelector('#programDock #playback');
  await click('[data-group=playback] .deskGrip');
  await click('.deskInspector [aria-label="Full width"]');
  await page.waitForSelector('#bottomDock #playback');
  await drag('[data-group=products] .deskCorner', [-242, 110]);
  const box = () =>
    page.$eval('[data-group=products]', (tile) => [
      tile.style.getPropertyValue('--fraction'),
      tile.style.getPropertyValue('--depth'),
    ]);
  const dims = await box();
  assert.ok(parseFloat(dims[0]) < 0.8 && parseFloat(dims[1]) >= 140);
  await click('#undoDesk');
  assert.deepEqual(await box(), ['1', 'auto']);
  await click('#redoDesk');
  assert.deepEqual(await box(), dims);
  await page.mouse.move(...(await center('[data-group=products] .deskCorner')));
  await page.mouse.down();
  await page.mouse.move(420, 850, { steps: 3 });
  await page.keyboard.press('Escape');
  await page.mouse.up();
  assert.deepEqual(await box(), dims, 'Escape must cancel only the active resize');
  // Cancelling an in-progress divider resize must preserve prior draft edits.
  const split = async () => page.$eval('#deskShare', (slider) => slider.value);
  const resizeDivider = async () => {
    const [x, y] = await center('#deskDivider');
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x - 80, y, { steps: 3 });
  };
  const originalShare = await split();
  await resizeDivider();
  assert.notEqual(await split(), originalShare);
  await page.keyboard.press('Escape');
  await page.mouse.up();
  assert.equal(await split(), originalShare);
  assert.deepEqual(await box(), dims);
  // A window resize invalidates drag coordinates. Releasing must not commit them.
  await page.mouse.move(...(await center('[data-group=products] .deskCorner')));
  await page.mouse.down();
  await page.mouse.move(420, 850, { steps: 3 });
  await page.setViewport({ width: 1280, height: 1400 });
  await page.waitForSelector('.deskGhost', { hidden: true, timeout: 1500 });
  await page.mouse.up();
  assert.deepEqual(await box(), dims);
  await page.setViewport({ width: 1468, height: 1500 });
  await verify();
  // A layout file must carry the resized panel through a reset and re-import.
  await section('files');
  const sizedLayout = await exportLayout(page);
  assert.deepEqual(sizedLayout.sizes, {
    products: { width: Math.round(parseFloat(dims[0]) * 100), height: parseFloat(dims[1]) },
  });
  const sizedFile = join(root, 'resized.json');
  await writeFile(sizedFile, JSON.stringify(sizedLayout));
  await click('#resetDesk');
  assert.deepEqual(await box(), ['1', 'auto']);
  await (await page.$('#deskOptions input')).uploadFile(sizedFile);
  await page.waitForFunction(() =>
    document.querySelector('#deskNote').textContent.includes('Imported'),
  );
  assert.deepEqual(await box(), dims);
  await save(page, 'Direct');
  await verify();
  const restored = await open(base);
  await restored.waitForSelector('#bottomDock #playback');
  await restored.waitForSelector('#productGroup .label', { visible: true });
  assert.deepEqual(
    await restored.$eval('[data-group=products]', (tile) => [
      tile.style.getPropertyValue('--fraction'),
      tile.style.getPropertyValue('--depth'),
    ]),
    dims,
  );
  await restored.setViewport({ width: 390, height: 844, hasTouch: true, isMobile: true });
  await restored.waitForSelector('#editDesk:enabled');
  await restored.tap('#editDesk');
  await restored.tap('[data-section=monitors]');
  const handle = '[data-group=tools] .deskCorner';
  await restored.$eval(handle, (el) => el.scrollIntoView({ block: 'center' }));
  const grip = await (await restored.$(handle)).boundingBox();
  const touch = await restored.touchscreen.touchStart(grip.x + 12, grip.y + 12);
  for (let i = 1; i <= 5; ++i) {
    await restored.evaluate(() => new Promise(requestAnimationFrame));
    await touch.move(grip.x + 12, grip.y + 12 + i * 16);
  }
  await touch.end();
  await restored.waitForSelector('#undoDesk:enabled');
  assert.ok(
    await restored.$eval(
      '[data-group=tools]',
      (el) => parseFloat(el.style.getPropertyValue('--depth')) > 100,
    ),
  );
  await restored.tap('[data-group=tools] .deskGrip');
  await restored.waitForSelector('.deskInspector');
  await restored.tap('[aria-label="Close panel options"]');
  await restored.tap('#cancelDesk');
  await restored.waitForSelector('#deskEditor[hidden]');
  await restored.close();
  await page.bringToFront();
  await click('#editDesk');
  await click('[data-section=files]');
  await click('#deskOptions button:last-child');
  await click('#deskOptions button:last-child');
  await page.waitForSelector('#deskEditor[hidden]');
  await page.setViewport({ width: 1468, height: 1100 });
  await verify();
  // Keep the full churn, but yield between edits as real input does. A single
  // synchronous task spanning the publisher lease is a source freeze.
  const statuses = [];
  const observeFrame = (r) => {
    if (r.url().startsWith(base + '/frame?')) statuses.push(r.status());
  };
  feed.on('response', observeFrame);
  await page.evaluate(async () => {
    const button = document.querySelector('#editDesk');
    const nodes = document.querySelectorAll('*').length;
    const canvases = Array.from(document.querySelectorAll('canvas'));
    for (let i = 0; i < 100; i++) {
      button.click();
      document.querySelector("[data-section=monitors]").click();
      document.querySelector('#deskOptions button:last-child').click();
      document.querySelector('#cancelDesk').click();
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    if (document.querySelectorAll('*').length > nodes + 10 || canvases.some((c) => !c.isConnected))
      throw Error('Editor leaked nodes or replaced canvases');
  });
  feed.off('response', observeFrame);
  assert.ok(statuses.includes(200) && statuses.every((n) => n === 200 || n === 304),
    'Clean feed must keep renewing during edits: ' + statuses.join(','));
  await verify();
  // Separately suspend publishing beyond the five-second lease. The monitor
  // must show its real slate and the desk must re-arm before it can recover.
  const session = await page.createCDPSession();
  await feed.bringToFront();
  await session.send('Page.setWebLifecycleState', { state: 'frozen' });
  try {
    await feed.waitForResponse((r) => r.url().startsWith(base + '/frame?') && r.status() === 204,
      { timeout: 9000 });
    await feed.waitForFunction((image) => document.querySelector('canvas').toDataURL() === image, {}, standby);
  } finally {
    await session.send('Page.setWebLifecycleState', { state: 'active' });
    await session.detach();
    await page.bringToFront();
  }
  await page.waitForSelector('body:not(.armed) #arm:enabled');
  await click('#arm');
  await connected();
  await verify();
  await click('#editDesk');
  await section('monitors');
  const divider = await page.$('#deskDivider');
  const rect = await divider.boundingBox();
  assert.ok(rect.x > 800 && rect.x < 1000, 'splitter between monitors');
  await page.mouse.move(rect.x + 8, rect.y + 100);
  await page.mouse.down();
  await page.mouse.move(780, rect.y + 100);
  await page.mouse.up();
  assert.notEqual(await page.$eval('#deskShare', (e) => e.value), '67');
  await page.focus('#deskDivider');
  await page.keyboard.press('ArrowRight');
  await click('#deskOptions button:last-child');
  await page.keyboard.press('Space');
  await verify();
  await page.keyboard.press('Escape');
  await page.waitForSelector('#deskEditor[hidden]');
  await verify();
  await click('#editDesk');
  await section('monitors');
  await click('#deskOptions button:last-child');
  await section('groups');
  await page.select('[aria-label="Move Rundown to"]', 'preview');
  await page.select('[aria-label="Move Products to"]', 'program');
  await section('tabs');
  await page.select('[aria-label="Move Graphics to"]', 'other');
  await click('#undoDesk');
  await page.waitForSelector('#extraGroup[hidden]');
  await click('#redoDesk');
  await page.waitForSelector('#extraGroup #graphics:not([hidden])');
  await section('products');
  await click('[aria-label="Move Velocity earlier"]');
  await section('tools');
  await click('[aria-label="Move Draw earlier"]');
  await verify();
  for (const width of [1468, 1255, 1205, 1150, 820, 390]) {
    await page.setViewport({ width, height: 960 });
    const overflow = await page.evaluate(() =>
      [document.documentElement, ...document.querySelectorAll('.line,button,.deskRow')]
        .filter((e) => e.scrollWidth > e.clientWidth + 2)
        .map((e) => [
          e.tagName,
          e.id,
          e.textContent.trim().slice(0, 18),
          e.scrollWidth - e.clientWidth,
        ]),
    );
    assert.deepEqual(overflow, [], String(width));
  }
  await page.setViewport({ width: 1468, height: 1100 });
  await section('files');
  const path = join(root, 'bad.json');
  await writeFile(path, JSON.stringify({ ...midnight(), credentials: 'not allowed' }));
  await (await page.$('#deskOptions input')).uploadFile(path);
  await page.waitForFunction(() =>
    document.querySelector('#deskNote').textContent.includes('Invalid'),
  );
  const exported = await exportLayout(page);
  assert.deepEqual(Object.keys(exported).sort(), Object.keys(midnight()).sort());
  assert.equal(exported.reverse, true);
  await writeFile(path, JSON.stringify(exported));
  await click('#resetDesk');
  await (await page.$('#deskOptions input')).uploadFile(path);
  await page.waitForFunction(() =>
    document.querySelector('#deskNote').textContent.includes('Imported'),
  );
  await save(page, 'Producer');
  await verify();
  // Leave confirmation open longer than the server's five-second ownership lease.
  await click('#editDesk');
  await section('files');
  await click('#deskOptions button:last-child');
  await page.waitForFunction(() =>
    document.querySelector('#deskNote').textContent.includes('Delete'),
  );
  const rev = async () => {
    const frame = await fetch(base + '/frame');
    if (frame.status !== 200) {
      const state = await page.evaluate(() =>
        ['output', 'message', 'deskNote'].map((id) => document.getElementById(id).textContent),
      );
      assert.fail('Unexpected frame status ' + frame.status + ': ' + state.join(' / '));
    }
    await frame.arrayBuffer();
    const revision = Number(frame.headers.get('X-Revision'));
    assert.ok(revision > 0);
    return revision;
  };
  await page.$eval('#pg', (canvas) => {
    canvas.encodes = 0;
    const encode = canvas.toBlob.bind(canvas);
    canvas.toBlob = (...args) => {
      canvas.encodes++;
      return encode(...args);
    };
  });
  const initial = await rev();
  const started = performance.now();
  let last = initial;
  do {
    await new Promise((resolve) => setTimeout(resolve, 500));
    last = await rev();
  } while (performance.now() - started < 5500);
  assert.ok(last > initial, 'Output heartbeat stalled in deletion confirmation');
  assert.equal(await page.$eval('#pg', (canvas) => canvas.encodes), 0, 'Held frame re-encoded');
  console.log('Feed revisions during confirmation:', initial, '→', last);
  await verify();
  await click('#deskOptions button:first-child');
  await click('#cancelDesk');
  await page.waitForSelector('#previewDock .shots');
  assert.equal(await page.$eval('#private', (el) => el.value), 'Cue storm track');
  assert.equal(await page.$eval('[aria-label="Credit 1"]', (el) => el.value), 'Desk camera');
  await verify();
  await click('[data-layout=director]');
  await page.waitForSelector('#editDesk:enabled');
  await page.waitForSelector('#bottomDock .shots');
  await click('#editDesk');
  await section('monitors');
  await page.focus('#deskDivider');
  await page.keyboard.press('ArrowRight');
  await save(page, 'Director test');
  await click('[data-layout=presenter]');
  await page.waitForSelector('#previewDock .shots');
  assert.equal(await page.$eval('#private', (el) => el.value), 'Cue storm track');
  assert.equal(await page.$eval('[aria-label="Credit 1"]', (el) => el.value), 'Desk camera');
  await verify();
  await page.bringToFront();
  // A held JPEG must be invalidated on the next cut, slate and return.
  const jpeg = async () => {
    const response = await fetch(base + '/frame');
    assert.equal(response.status, 200);
    return Buffer.from(await response.arrayBuffer());
  };
  const changeProgram = async (selector) => {
    const previous = await jpeg();
    await page.locator(selector).click();
    // An in-flight heartbeat can advance the revision without changing pixels.
    const deadline = performance.now() + 4000;
    do {
      await new Promise((resolve) => setTimeout(resolve, 100));
      const current = await jpeg();
      if (!current.equals(previous)) return current;
    } while (performance.now() < deadline);
    assert.fail('Clean feed did not change after ' + selector);
  };
  const taken = await changeProgram('#take');
  await changeProgram('#safe');
  assert.ok((await changeProgram('#back')).equals(taken));
  await click('#arm');
  await stale.bringToFront();
  await stale.click('#editDesk');
  await stale.click('#saveDesk');
  await stale.waitForFunction(() =>
    document.querySelector('#deskNote').textContent.includes('Another desk'),
  );
  await stale.click('#cancelDesk');
  await stale.reload();
  await stale.waitForSelector('#previewDock .shots');
  await stale.waitForSelector('#extraGroup #graphics');
  await stale.waitForSelector('#tools [data-tool=pen]:first-child');
  await stale.waitForSelector('#products [data-product=VEL]:first-child');
  await stale.click('#tools [data-tool=pen]');
  await stale.waitForSelector('[data-tool=pen][aria-pressed=true]');
  await stale.click('#products [data-product=REF]');
  await stale.waitForSelector('[data-product=REF][aria-pressed=true]');
  await stale.waitForSelector('#take:enabled');
  await stale.click('#extraTabs [data-tab=graphics]');
  await stale.waitForSelector('#extraGroup #graphics[hidden]');
  await stale.waitForSelector('#panelGroup #warnings:not([hidden])');
  await stale.bringToFront();
  // Hold a Director read while switching back. Standby must not enable editing
  // before loading completes, and a late response must not replace Presenter.
  const pending = stale.waitForRequest(other + '/layouts?mode=director');
  holdDirector.add(stale);
  await stale.click('[data-layout=director]');
  const request = await pending;
  await stale.click('#safe');
  assert.equal(await stale.$eval('#editDesk', (e) => e.disabled), true);
  await stale.click('[data-layout=presenter]');
  await stale.waitForSelector('#previewDock .shots');
  const finished = stale.waitForResponse((r) => r.request() === request);
  await request.continue();
  await finished;
  await stale.click('#editDesk');
  assert.equal(
    await stale.$eval('#savedDesk', (e) => e.selectedOptions[0].textContent),
    'Producer',
  );
  await stale.click('#resetDesk');
  await save(stale);
  await stale.waitForSelector('#bottomDock .shots');
  // Restoring Midnight must survive a relaunch without any custom sizing wrappers.
  await stale.reload();
  await stale.waitForSelector('#editDesk:enabled');
  await stale.waitForSelector('#bottomDock .shots');
  assert.equal(await stale.$('.deskTile, .deskGrip, .deskCorner'), null);
  await stale.click('#editDesk');
  assert.equal(await stale.$eval('#savedDesk', (e) => e.value), '-1');
  await stale.click('[data-section=monitors]');
  assert.equal(await stale.$eval('#deskShare', (e) => e.value), '67');
  await stale.click('#cancelDesk');
  await stale.click('[data-layout=director]');
  await stale.waitForSelector('#editDesk:enabled');
  await stale.click('#editDesk');
  await stale.click('[data-section=monitors]');
  assert.equal(await stale.$eval('#deskShare', (e) => e.value), '51');
  await stale.click('[data-section=files]');
  await stale.click('#deskOptions button:nth-of-type(3)');
  await stale.type('#deskName', 'Midnight');
  await stale.click('#nameSave');
  await stale.waitForSelector('#nameError:not(:empty)');
  await stale.click('#deskName', { clickCount: 3 });
  await stale.type('#deskName', 'Second director');
  await stale.click('#nameSave');
  await stale.waitForSelector('#deskEditor[hidden]');
  await stale.click('#editDesk');
  await stale.select('#savedDesk', '0');
  await stale.click('[data-section=files]');
  await stale.click('#deskOptions button:last-child');
  await stale.click('#deskOptions button:last-child');
  await stale.waitForSelector('#deskEditor[hidden]');
  await stale.click('#editDesk');
  assert.equal(
    await stale.$eval('#savedDesk', (e) => e.selectedOptions[0].textContent),
    'Second director',
  );
  await stale.click('[data-section=files]');
  await stale.click('#deskOptions button:last-child');
  await stale.click('#deskOptions button:last-child');
  await stale.waitForSelector('#deskEditor[hidden]');
  await stale.click('#editDesk');
  assert.equal(await stale.$eval('#savedDesk', (e) => e.value), '-1');
  await stale.click('[data-section=monitors]');
  assert.equal(await stale.$eval('#deskShare', (e) => e.value), '50');
  await stale.click('#cancelDesk');
  if (process.platform === 'linux') {
    await writeFile(join(root, 'hookecho', 'broadcast-layouts', 'presenter.json'), '{');
    await stale.reload();
    await stale.waitForSelector('#previewDock .shots');
    await stale.click('#editDesk');
    await save(stale);
    await stale.reload();
    await stale.waitForSelector('#previewDock .shots');
  }
  await stale.waitForSelector('#editDesk:enabled');
  await stale.click('[data-layout=presenter]');
  await stale.waitForSelector('#editDesk:enabled');
  await stale.click('#editDesk');
  const flexSplit = await stale.waitForSelector('#broadcastWorkspace .flexlayout__row > .flexlayout__splitter_horz');
  const flexBox = await flexSplit.boundingBox();
  await stale.mouse.move(flexBox.x + flexBox.width / 2, flexBox.y + flexBox.height / 2);
  await stale.mouse.down();
  await stale.mouse.move(flexBox.x - 70, flexBox.y + flexBox.height / 2, { steps: 10 });
  await stale.mouse.up();
  await stale.waitForSelector('#undoDesk:enabled');
  await save(stale, 'Flex check');
  const monitor = '#broadcastWorkspace:not(.wf-edit) #pv';
  await stale.waitForSelector(monitor);
  const width = await stale.$eval(monitor, e => e.clientWidth);
  await stale.reload();
  await stale.waitForSelector(monitor);
  await stale.waitForFunction((selector, w) => document.querySelector(selector)?.clientWidth === w, {}, monitor, width);
  assert.deepEqual(errors, []);
  console.log(
    'Drag, touch, resize, cancel, undo, ordering, validation, clean feed, mode isolation, Midnight restore, port recovery and concurrent saves passed.',
  );
} finally {
  await browser.close();
  for (const child of children) child.kill();
  await rm(root, { recursive: true, force: true });
}
