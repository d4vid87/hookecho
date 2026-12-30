// Integration check against the packaged viewer and real NOAA archive objects.
import assert from 'node:assert/strict';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import puppeteer from 'puppeteer';
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_PATH,
  args: [
    '--enable-unsafe-webgpu',
    '--no-sandbox',
    '--enable-unsafe-swiftshader',
    '--use-gl=angle',
    '--use-angle=swiftshader',
  ],
});
try {
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', (e) => {
    errors.push(String(e));
    console.error(e);
  });
  page.on('response', (r) => {
    if (r.status() >= 400) console.warn(r.status(), new URL(r.url()).pathname.slice(0, 100));
  });
  page.on('console', (m) => {
    if (m.type() === 'error' || m.text().includes('Storm volume:')) console.log(m.text().slice(0, 1200));
  });
  await page.evaluateOnNewDocument(() => {
    if (window === window.top && /^https?:$/.test(location.protocol)) {
      localStorage.setItem(
        'hookecho-settings',
        JSON.stringify({
          setup_done: true,
          seeded_workspaces: true,
          default_site: 'KTLX',
          radar_workspace: true,
          mute_alerts: true,
        }),
      );
    }
  });
  await page.setViewport({ width: 1468, height: 950 });
  await page.goto((process.env.HOOKECHO_LIVE_URL || 'http://127.0.0.1:4399/') + '#goto=KTLX,-97.5,35.33,9', {
    waitUntil: 'domcontentloaded',
  });
  await page.waitForFunction(() => !!window.__openStormVolume && !document.querySelector('#boot'), {
    timeout: 60000,
  });
  const object = 'KTLX20130520_201643_V06.gz';
  await page.evaluate(
    (id) =>
      window.__openStormVolume('KTLX', -97.5, 35.33, false, id, {
        motion: {
          source: 'Cell',
          toward: 55,
          knots: 21,
          at: Date.parse('2013-05-20T20:16:00Z'),
          until: Date.parse('2013-05-20T20:31:00Z'),
        },
      }),
    object,
  );
  const f = await (await page.waitForSelector('#storm-volume iframe')).contentFrame();
  const check = async (key, product, id, unit) => {
    await f.waitForSelector('body.live #cases:enabled', { timeout: 100000 });
    await f.evaluate(
      () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))),
    );
    const info = await f.evaluate(() => {
      const el = (s) => document.querySelector(s);
      return [
        el('#cases').value,
        el('#product').value,
        el('#station').title,
        el('#unit').textContent,
        el('#loading').hidden,
        el('#dbz').textContent,
        el('#period').textContent,
        el('#notice').hidden,
      ];
    });
    console.log(...info);
    assert.deepEqual(info.slice(0, 5), [key, product, id, unit, true]);
    assert.equal(info[7], true);
    assert.ok(Number.isFinite(Number(info[5])));
    assert.ok(await f.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  };
  const shot = async (name) => {
    if (process.env.VOLUME_SCREENSHOT)
      await page.screenshot({ path: process.env.VOLUME_SCREENSHOT + name + '.png' });
  };
  await check('map', 'ref', object, 'dBZ');
  assert.equal(await f.$eval('#mode', (el) => el.value), 'lit');
  assert.equal(await f.$eval('#floor', (el) => el.value), '50');
  await shot('ref');
  await f.click('#split');
  await f.waitForFunction(() => innerWidth < 800);
  const widths = () =>
    page.evaluate(() =>
      ['#hookecho', '#storm-volume'].map((id) => document.querySelector(id).getBoundingClientRect().width),
    );
  const [mapWidth, volumeWidth] = await widths();
  assert.ok(mapWidth > 600 && volumeWidth > 600 && Math.abs(mapWidth + volumeWidth - 1468) < 2);
  await page.focus('#storm-volume [role=separator]');
  await page.keyboard.press('ArrowLeft');
  assert.ok((await widths())[0] < mapWidth);
  await shot('split');
  const handle = await (await page.$('#storm-volume [role=separator]')).boundingBox();
  await page.mouse.move(handle.x + 4, handle.y + 32);
  await page.mouse.down();
  await page.mouse.move(1200, handle.y + 32, { steps: 3 });
  await page.mouse.up();
  await page.setViewport({ width: 840, height: 950 });
  await f.waitForFunction(() => innerWidth < 450);
  assert.ok((await widths())[1] >= 380, 'volume keeps its minimum width after window resize');
  await page.setViewport({ width: 1468, height: 950 });
  await page.waitForFunction(() => document.querySelector('#hookecho').offsetWidth > 1000);
  await page.mouse.move(1092, handle.y + 32);
  await page.mouse.down();
  await page.mouse.move(190, handle.y + 32, { steps: 3 });
  await page.mouse.up();
  await page.setViewport({ width: 840, height: 950 });
  await f.waitForFunction(() => innerWidth < 600);
  const [narrowMap, narrowVolume] = await widths();
  assert.ok(narrowMap >= 260 && narrowVolume >= 380 && Math.abs(narrowMap + narrowVolume - 840) < 2);
  await page.setViewport({ width: 1468, height: 950 });
  await f.waitForFunction(() => innerWidth > 1100);
  await f.click('#split');
  await f.waitForFunction(() => innerWidth > 1400);
  assert.equal((await widths())[0], 1468);
  await f.click('#profileToggle');
  await f.click('#through');
  await f.waitForSelector('#swing', { visible: true, timeout: 5000 });
  assert.equal(await f.$eval('[data-view="slice"]', (el) => el.getAttribute('aria-pressed')), 'true');
  await f.click('[data-view="3d"]');
  await f.$eval('#floor', (el) => {
    el.value = '42';
    el.dispatchEvent(new Event('input'));
  });
  await f.click('#cut');
  const { x, y, width, height } = await (await f.$('#scene')).boundingBox();
  await page.mouse.move(x + width * 0.42, y + height * 0.48);
  await page.mouse.down();
  await page.mouse.move(x + width * 0.59, y + height * 0.52, { steps: 5 });
  await page.mouse.up();
  await f.$eval('#swing', (el) => {
    el.value = '30';
    el.dispatchEvent(new Event('input'));
  });
  assert.equal(await f.$eval('#angleValue', (el) => el.textContent), '30°');
  await f.click('#orbit');
  await f.$eval('#slice', (el) => {
    el.value = '1.5';
    el.dispatchEvent(new Event('input'));
  });
  for (const [product, unit] of [
    ['vel', 'm/s'],
    ['sw', 'm/s'],
    ['rot', 'm/s/km'],
    ['srv', 'm/s'],
    ['cc', 'CC'],
    ['zdr', 'dB'],
    ['kdp', '°/km'],
    ['ref', 'dBZ'],
  ]) {
    await f.select('#product', product);
    await check('map', product, object, unit);
    if (product === 'kdp')
      assert.ok(Math.abs(parseFloat(await f.$eval('#dbz', (el) => el.textContent))) <= 15);
    if (product === 'srv') {
      assert.match(await f.$eval('#derived', (el) => el.textContent), /Cell · 20:16 UTC/);
      assert.equal(await f.$eval('#toward', (el) => el.value), '55');
      assert.equal(await f.$eval('#knots', (el) => el.value), '21');
    }
    assert.equal(await f.$eval('#slice', (el) => el.value), '1.5');
    assert.equal(await f.$eval('#orbit', (el) => el.ariaPressed), 'true');
    await shot('slice-' + product);
  }
  assert.equal(await f.$eval('#floor', (el) => el.value), '42');
  await f.click('#appearance');
  await f.select('#palette', 'Contrast');
  await f.click('#footprint');
  await f.click('#done');
  await f.click('#appearance');
  await f.select('#palette', 'Classic');
  await f.click('#footprint');
  await f.click('#done');
  await f.select('#cases', 'dallas');
  await check('dallas', 'ref', 'KFWS20191021_021306_V06', 'dBZ');
  assert.equal(await f.$eval('#mode', (el) => el.value), 'lit');
  assert.equal(await f.$eval('#dbz', (el) => el.textContent), '68.0');
  assert.equal(await f.$eval('#floor', (el) => el.value), '50');
  await f.waitForSelector('#steps:not([hidden]) #next:enabled');
  await shot('dallas');
  await f.click('#trendOpen');
  await f.waitForSelector('#stormId option[value="E3"]', { timeout: 40000 });
  await f.select('#stormId', 'E3');
  assert.match(await f.$eval('#plots', (el) => el.textContent), /61 dBZ/);
  await f.$eval('#timeSlider', (el) => {
    el.value = 0;
    el.dispatchEvent(new Event('input'));
  });
  assert.notEqual(await f.$eval('#timePoint', (el) => el.textContent), '02:13 UTC');
  await f.click('#trendClose');
  await f.click('[data-view=top]');
  await f.click('#heightMode');
  await f.$eval('#level', (el) => {
    el.value = 3;
    el.dispatchEvent(new Event('input'));
  });
  assert.match(await f.$eval('#levelText', (el) => el.textContent), /^3 km/);
  assert.ok(Math.abs(parseFloat(await f.$eval('#height', (el) => el.textContent)) - 3) <= 0.25);
  await f.click('#heightMode');
  await f.click('[data-view="3d"]');
  await f.click('#appearance');
  await f.click('#groundLayers summary');
  for (const name of ['towns', 'borders', 'roads', 'warnings', 'radarSite', 'tracks']) {
    const old = await f.$eval('#' + name, (el) => el.checked);
    await f.click('#' + name);
    assert.notEqual(await f.$eval('#' + name, (el) => el.checked), old);
    await f.click('#' + name);
  }
  await f.click('#groundLayers summary');
  await f.click('#done');
  const dir = await mkdtemp(join(tmpdir(), 'storm-volume-'));
  try {
    const session = await page.createCDPSession();
    await session.send('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: dir });
    await f.click('#appearance');
    await f.click('#saveImage');
    const file = join(dir, 'KFWS20191021_021306_V06-ref.png');
    let png;
    for (let i = 0; i < 100 && !png; i++) {
      await delay(100);
      png = await readFile(file).catch((error) => {
        if (error.code !== 'ENOENT') throw error;
      });
    }
    assert.ok(png, 'Missing volume export');
    assert.equal(png.toString('hex', 0, 8), '89504e470d0a1a0a');
    assert.deepEqual(
      [png.readUInt32BE(16), png.readUInt32BE(20)],
      await f.$eval('#scene', (el) => [el.width, el.height + 38]),
    );
    await f.click('#done');
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
  await f.click('#iso');
  assert.equal(await f.$eval('#mode', (el) => el.value), 'iso');
  await shot('iso');
  await f.click('#iso');
  await f.click('#appearance');
  await f.click('#advanced summary');
  await f.click('#curve');
  await f.click('#saveCurve');
  assert.equal(await f.$eval('#probe', (el) => el.textContent), 'Saved');
  await f.click('#clearCurve');
  await f.click('#loadCurve');
  assert.equal(await f.$eval('#probe', (el) => el.textContent), 'Loaded');
  await f.click('#clearCurve');
  await f.click('#done');
  await f.click('#next');
  await check('dallas', 'ref', 'KFWS20191021_021845_V06', 'dBZ');
  assert.match(await f.$eval('#steps', (el) => el.title), /KFWS20191021_021845_V06/);
  await f.click('#prev');
  await check('dallas', 'ref', 'KFWS20191021_021306_V06', 'dBZ');
  await f.click('#peak');
  assert.equal(await f.$eval('#dbz', (el) => el.textContent), '74.5');
  await f.click('#appearance');
  await f.select('#preset', '55');
  await f.click('#done');
  assert.equal(await f.$eval('#floor', (el) => el.value), '55');
  await f.select('#cases', 'reno');
  await check('reno', 'ref', 'KTLX20130531_232345_V06.gz', 'dBZ');
  await shot('reno');
  await page.setViewport({ width: 393, height: 852 });
  await f.select('#cases', 'bridge');
  await check('bridge', 'ref', 'KTLX19990503_235123.gz', 'dBZ');
  for (const product of ['cc', 'zdr', 'kdp'])
    assert.equal(await f.$eval('#product option[value=' + product + ']', (el) => el.disabled), true);
  await shot('phone');
  await page.setViewport({ width: 320, height: 568 });
  const peak = await (await f.$('#peak')).boundingBox();
  await f.click('#expandAnalysis');
  const iso = await (await f.$('#iso')).boundingBox();
  assert.ok(iso.y >= peak.y + peak.height);
  await page.setViewport({ width: 393, height: 852 });
  await f.select('#product', 'vel');
  await check('bridge', 'vel', 'KTLX19990503_235123.gz', 'm/s');
  await f.click('[data-view=slice]');
  await f.click('#orbit');
  await shot('phone-slice');
  await f.select('#cases', 'moore');
  await check('moore', 'ref', object, 'dBZ');
  await f.click('#back');
  await page.waitForSelector('#storm-volume', { hidden: true });
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
