// Run with run.sh. Check the production React and FlexLayout bindings using
// the standalone viewer's local Level II data (no external tile requests).
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';

const browser = await puppeteer.launch({ args: ['--no-sandbox'], executablePath: process.env.CHROME_PATH });
try {
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(String(error)));
  const url = process.env.HOOKECHO_PREVIEW_URL || 'http://127.0.0.1:4363/';
  const key = 'hookecho-volume-layout-v2-Desktop · landscape';
  const settle = () =>
    page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  const box = async (selector) =>
    (await page.waitForSelector(selector, { visible: true, timeout: 5000 })).boundingBox();
  const ready = async () => {
    await page.waitForSelector('#loading[hidden]');
    await settle();
    await page.evaluate(() => {
      window.originalScene = document.getElementById('scene');
    });
  };
  const sceneIntact = async () => {
    await settle();
    assert.ok(
      await page.evaluate(
        () =>
          document.querySelectorAll('#scene').length === 1 &&
          document.getElementById('scene') === window.originalScene &&
          window.originalScene.clientWidth > 0 &&
          document.getElementById('dbz').textContent === '69.5',
      ),
    );
  };
  await page.setViewport({ width: 1468, height: 1150 });
  await page.goto(url);
  await ready();
  const scene = await box('#scene');
  assert.equal(scene.width, 1468);
  assert.equal(scene.height, 980);
  const threshold = async (value, key) => {
    await page.click('#threshold');
    await page.waitForSelector('.filter input[type=number]', { visible: true, timeout: 2000 });
    await page.keyboard.type(value);
    await page.keyboard.press(key);
    await settle();
    return page.$eval('#floor', (el) => el.value);
  };
  assert.equal(await threshold('48.5', 'Enter'), '48.5');
  assert.equal(await threshold('37', 'Escape'), '48.5');
  assert.equal(await threshold('95.5', 'Enter'), '48.5');
  await page.keyboard.press('Escape');
  await page.click('#profileToggle');
  await settle();
  const inspector = await box('#inspector');
  assert.ok(inspector.width >= 310 && inspector.width <= 325);
  const split = await box('.inspecting .flexlayout__splitter');
  await page.mouse.move(split.x + split.width / 2, split.y + split.height / 2);
  await page.mouse.down();
  await page.mouse.move(split.x - 48, split.y + split.height / 2, { steps: 5 });
  await page.mouse.up();
  await settle();
  const resized = (await box('#inspector')).width;
  assert.ok(resized >= 350 && resized <= 400, 'inspector resizes outside layout editing');
  await page.click('#appearance');
  await settle();
  assert.ok(Math.abs((await box('#looks')).width - resized) < 4);
  assert.equal(await page.$eval('#inspector', (el) => el.hidden), true);
  await page.keyboard.press('Escape');
  await sceneIntact();
  assert.deepEqual(await box('#scene'), scene);

  await page.click('#editVolume');
  await sceneIntact();
  // Move the actual FlexLayout tab with the mouse, then use the keyboard
  // alternative. Both must work without replacing the viewer or the slider.
  const cameraTab = await box('#flexlayout-tabbutton-camera');
  const viewTab = await box('#flexlayout-tabbutton-views');
  const x = cameraTab.x + cameraTab.width / 2, y = cameraTab.y + cameraTab.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 12, y + 6, { steps: 3 });
  await settle();
  await page.mouse.move(viewTab.x + viewTab.width - 9, viewTab.y + viewTab.height / 2, { steps: 14 });
  await settle();
  await page.mouse.up();
  await page.waitForSelector('.flexlayout__tabset:has(#flexlayout-tabbutton-camera) #flexlayout-tabbutton-views');
  await sceneIntact();
  await page.select('#moveGroup', 'views');
  await page.select('#moveTo', 'home');
  assert.ok(await page.$('header #views'));
  await page.select('#moveGroup', 'camera');
  await page.select('#moveTo', 'left');
  await sceneIntact();
  assert.ok((await box('.zoom')).x < (await box('#scene')).x);
  assert.equal(await threshold('45', 'Enter'), '45');
  await page.click('#volumeCancel');
  await sceneIntact();
  assert.ok(await page.$('#stage .zoom'));
  assert.equal(await page.evaluate((key) => localStorage.getItem(key), key), null);
  await page.click('#editVolume');
  await page.select('#moveGroup', 'camera');
  await page.select('#moveTo', 'home');
  await page.click('#volumeDone');
  await sceneIntact();
  await page.reload();
  await ready();
  assert.ok(await page.$('#stage .zoom'));
  assert.ok(await page.$('#volumeWorkspace #views'));
  assert.equal(
    await page.$eval('#inspector', (el) => el.hidden),
    false,
    'pinned profile stays open across load',
  );
  // Previewing the default layout must not overwrite a saved arrangement.
  const saved = await page.evaluate((key) => localStorage.getItem(key), key);
  await page.click('#editVolume');
  await page.click('#volumeDefault');
  await sceneIntact();
  assert.ok(await page.$('header #views'));
  await box('#volumeResetHint');
  assert.ok(await page.$('#moveTo:disabled'));
  await page.click('#volumeCancel');
  await sceneIntact();
  assert.ok(await page.$('#volumeWorkspace #views'));
  assert.equal(await page.evaluate((key) => localStorage.getItem(key), key), saved);
  await page.click('#editVolume');
  await box('#volumeEditHint');
  await page.click('#volumeDefault');
  await page.click('#volumeDone');
  await sceneIntact();
  assert.deepEqual(await box('#scene'), scene);
  assert.deepEqual(await page.evaluate((key) => JSON.parse(localStorage.getItem(key)), key), {});
  await page.evaluate(
    (key) =>
      localStorage.setItem(
        key,
        JSON.stringify({ flex: { w: 1, children: [{ w: 1, tabs: ['stage', 'views'], selected: 0 }] } }),
      ),
    key,
  );
  await page.reload();
  await ready();
  await sceneIntact();
  assert.ok(await page.$('header #views'));
  await page.setViewport({ width: 393, height: 852, hasTouch: true, isMobile: true });
  await ready();
  await page.tap('#profileToggle');
  await settle();
  assert.ok((await box('#inspector')).y > (await box('#scene')).y);
  await page.tap('#profileClose');
  await sceneIntact();
  assert.deepEqual(errors, []);
  console.log(
    'Canvas identity, exact filter entry, inspector resize, docking, save, cancel, recovery and touch passed.',
  );
} finally {
  await browser.close();
}
