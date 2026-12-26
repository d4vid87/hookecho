import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';

const browser = await puppeteer.launch({ args: ['--no-sandbox'], executablePath: process.env.CHROME_PATH });
try {
  for (const width of [1392, 393]) {
    const page = await browser.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(String(e)));
    await page.setViewport({
      width,
      height: width === 393 ? 852 : 925,
      deviceScaleFactor: width === 393 ? 2 : 1,
      isMobile: width === 393,
      hasTouch: width === 393,
    });
    await page.goto(process.env.HOOKECHO_PREVIEW_URL || 'http://127.0.0.1:4363/', {
      waitUntil: 'networkidle0',
    });
    const text = (sel) => page.$eval(sel, (e) => e.textContent);
    const click = async (sel) => (width === 393 ? page.tap(sel) : page.click(sel));
    const range = async (sel, value) =>
      page.$eval(
        sel,
        (e, v) => {
          e.value = v;
          e.dispatchEvent(new Event('input'));
        },
        value,
      );
    const wait = () =>
      page.evaluate(
        () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))),
      );
    const fits = async () =>
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    assert.equal(await text('#dbz'), '69.5');
    await fits();
    assert.equal(await page.$eval('#inspector', (e) => e.hidden), true);
    await click('#cut');
    await page.keyboard.press('Escape');
    assert.equal(await page.$eval('[data-view="3d"]', (e) => e.getAttribute('aria-pressed')), 'true');
    await click('#shell');
    await wait();
    assert.equal(await page.$eval('#shell', (e) => e.getAttribute('aria-pressed')), 'true');
    await click('#shell');
    await click('#cut');
    await wait();
    await page.$eval('#scene', (e) => e.scrollIntoView({ block: 'center' }));
    const region = await (await page.$('#scene')).boundingBox();
    for (const offset of [-1, 1]) {
      const x = region.x + region.width * (0.5 + 0.13 * offset);
      const y = region.y + region.height * (0.5 + 0.08 * offset);
      await (width === 393 ? page.touchscreen.tap(x, y) : page.mouse.click(x, y));
      await wait();
    }
    assert.match(await text('#hint'), /A → B/);
    await click('[data-view="3d"]');
    await click('#peak');
    await wait();
    await click('#cut');
    const drag = await (await page.$('#scene')).boundingBox();
    await page.mouse.move(drag.x + drag.width * 0.4, drag.y + drag.height * 0.45);
    await page.mouse.down();
    await page.mouse.move(drag.x + drag.width * 0.6, drag.y + drag.height * 0.55, { steps: 4 });
    await page.mouse.up();
    await wait();
    assert.match(await text('#hint'), /A → B/);
    await click('[data-view="3d"]');
    await click('#peak');
    await click('#about');
    await page.waitForSelector('dialog[open]');
    await click('dialog button');
    await click('[data-scale="2"]');
    await click('[data-view="slice"]');
    await wait();
    assert.equal(await text('#distance'), '1 km S');
    await range('#slice', 40);
    await range('#floor', 65);
    await wait();
    assert.equal(await page.$eval('#empty', (e) => e.hidden), false);
    await range('#slice', -1);
    await range('#floor', 35);
    await click('#peak');
    await wait();
    await click('#profileToggle');
    await click('summary');
    assert.match(await text('#source'), /17.875 km/);
    await page.focus('#profile');
    await page.keyboard.press('ArrowUp');
    assert.match(await text('#status'), /profile/);
    await click('#profileToggle');
    await click('[data-view="top"]');
    await click('[data-view="3d"]');
    await click('#plus');
    await click('#minus');
    await click('#reset');
    await wait();
    await page.$eval('#scene', (e) => e.scrollIntoView({ block: 'center' }));
    const box = await (await page.$('#scene')).boundingBox();
    const x = box.x + box.width / 2,
      y = box.y + box.height / 2;
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + 55, y + 15, { steps: 5 });
    await page.mouse.up();
    await wait();
    await page.mouse.click(x, y);
    assert.match(await text('#status'), /Selected cell/);
    await fits();
    for (const [station, peak] of [
      ['KBMX', '65.0'],
      ['KTLH', '51.5'],
      ['KTLX', '69.5'],
    ]) {
      await page.select('#scan', station);
      await page.waitForFunction(
        (s) => document.querySelector('#period').textContent.startsWith(s),
        {},
        station,
      );
      assert.equal(await text('#dbz'), peak);
      await fits();
    }
    assert.deepEqual(errors, []);
    console.log(width, 'px controls and scans passed');
    await page.close();
  }
} finally {
  await browser.close();
}
