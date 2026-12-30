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
    const activate = (sel) => (width === 393 ? page.tap(sel) : page.click(sel));
    const click = async (sel) => {
      if (width === 393 && ['#editVolume', '#appearance', '#about'].includes(sel)) await activate('#more');
      await activate(sel);
    };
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
    await click('#details summary');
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
    // Rearranging the existing controls must preserve the scene and its selection.
    const before = await text('#dbz');
    await click('#appearance');
    await click('#arrange summary');
    await page.select('#place-camera', 'Left');
    await page.select('#place-views', 'Below');
    await page.select('#place-tools', 'Above');
    await page.select('#place-legend', 'First');
    await page.select('#place-panel', 'Left');
    await page.select('#place-profile', 'Left');
    await page.select('#place-height', '60%');
    await click('#layoutSave');
    await click('#done');
    await wait();
    await fits();
    assert.equal(await text('#dbz'), before);
    assert.ok(await page.$eval('#stage', el => Math.abs(el.clientHeight - innerHeight * 0.6) <= 1));
    assert(await page.$('#volumeDock #views'));
    assert((await (await page.$('.zoom')).boundingBox()).x < 60);
    await click('#cut');
    await page.$eval('#scene', (e) => e.scrollIntoView({ block: 'center' }));
    const scene = await (await page.$('#scene')).boundingBox();
    const middle = {x: scene.x + scene.width / 2, y: scene.y + scene.height / 2};
    const client = await page.createCDPSession();
    await client.send('Input.dispatchTouchEvent', {type:'touchStart', touchPoints:[middle]});
    await client.send('Input.dispatchTouchEvent', {type:'touchCancel', touchPoints:[]});
    await wait();
    await page.mouse.click(middle.x - 40, middle.y);
    await wait();
    assert.doesNotMatch(await text('#hint'), /A → B/);
    await page.mouse.click(middle.x + 40, middle.y);
    await wait();
    assert.match(await text('#hint'), /A → B/);
    await click('#appearance');
    await click('#layoutReset');
    await click('#layoutCancel');
    assert(await page.$('#volumeDock #views'));
    await click('#done');
    if (width === 393) {
      await page.setViewport({...page.viewport(), width:852, height:393});
      await page.waitForSelector('header #views');
      await page.setViewport({...page.viewport(), width:393, height:852});
      await page.waitForSelector('#volumeDock #views');
      await fits();
    }
    await click('#editVolume');
    const slot = '#volumeWorkspace #stage';
    await page.waitForSelector(slot, { visible: true });
    const split = await page.waitForSelector('#volumeWorkspace .flexlayout__row > .flexlayout__splitter_vert');
    const rect = await split.boundingBox();
    const height = () => page.$eval(slot, el => el.clientHeight);
    const beforeHeight = await height();
    await page.mouse.move(rect.x + rect.width / 2, rect.y + rect.height / 2);
    await page.mouse.down();
    await page.mouse.move(rect.x + rect.width / 2, rect.y + 60, { steps: 8 });
    await page.mouse.up();
    await wait();
    assert(Math.abs(await height() - beforeHeight) > 10, '3D scene resizes with the splitter');
    await click('#volumeDone');
    const saved = '#volumeWorkspace:not(.wf-edit) #scene';
    await page.waitForSelector(saved, { visible: true });
    await wait();
    const resized = await height();
    await page.reload({ waitUntil: 'networkidle0' });
    await page.waitForSelector(saved, { visible: true });
    assert(Math.abs(await height() - resized) < 3, '3D split restored');
    await click('#editVolume');
    await page.waitForSelector('#volumeWorkspace.wf-edit');
    await click('#volumeDefault');
    await click('#volumeDone');
    await page.waitForSelector('main #scene', { visible: true });
    assert(await page.$('header #views'));
    assert.deepEqual(errors, []);
    console.log(width, 'px controls and scans passed');
    await page.close();
  }
} finally {
  await browser.close();
}
