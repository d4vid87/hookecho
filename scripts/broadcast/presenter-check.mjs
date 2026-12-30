// Exercise failure recovery on the packaged desk without relying on public feeds.
import assert from 'node:assert/strict';

export async function checkPresenter(browser, base) {
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  const scan = 'KFWS20191021_021306_V06';
  const time = Date.parse('2019-10-21T02:17:28Z');
  const meta = {
    time,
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
  const data = Buffer.concat([
    Buffer.from(JSON.stringify({ meta, size: 4 }) + '\n'),
    Buffer.from([190, 130, 140, 150]),
  ]);
  let broken = true,
    slow = false;
  const feature = {
    properties: {
      ps: 'Tornado Warning',
      wfo: 'FWD',
      year: 2019,
      phenomena: 'TO',
      eventid: 41,
      polygon_begin: new Date(time - 60000),
      expire: new Date(time + 60000),
    },
    geometry: {
      type: 'Polygon',
      coordinates: [
        [
          [-97, 33],
          [-96.7, 33],
          [-97, 32.9],
          [-97, 33],
        ],
      ],
    },
  };
  await page.setViewport({ width: 1280, height: 900 });
  await page.setRequestInterception(true);
  page.on('request', (r) => {
    const { pathname } = new URL(r.url());
    const json = (v) => r.respond({ contentType: 'application/json', body: JSON.stringify(v) });
    if (pathname === '/reports') {
      const properties = { lon: -97, lat: 33, valid: new Date(time - 60000), typetext: 'Hail' };
      return json({
        features: [
          { properties: { ...properties, city: 'Earlier', product_id: '201910210215' } },
          { properties: { ...properties, city: 'Future', product_id: '201910210218' } },
        ],
      });
    }
    if (pathname === '/scans') return json([scan]);
    if (pathname === '/data') return r.respond({ body: data });
    if (pathname.startsWith('/tile/'))
      return broken ? r.abort() : r.respond({ body: Buffer.alloc(0) });
    if (pathname === '/warnings') {
      if (slow) return;
      return json({ updated: new Date(), features: [feature] });
    }
    return r.continue();
  });
  const checkDefault = async () => {
    await page.waitForSelector('[data-layout=presenter][aria-pressed=true].on');
    assert.equal(await page.$eval('#output', (e) => e.textContent), 'Local only');
    assert.equal(await page.$eval('#arm', (e) => e.textContent), 'Arm output');
    assert.equal(await page.$eval('body', (e) => e.classList.contains('director')), false);
  };
  try {
    await page.goto(base);
    await page.waitForSelector('#list .shot');
    await checkDefault();
    assert.match(await page.$eval('#reason', (e) => e.textContent), /Map incomplete/);
    broken = false;
    await page.click('#retry');
    await page.waitForSelector('#take:enabled');
    assert.equal(
      await page.$eval('#reason', (e) => e.textContent),
      '',
      'Refresh must retry missing tiles',
    );
    const program = () => page.$eval('#pg', (c) => c.toDataURL());
    const held = await program();
    await page.click('#library');
    await page.type('#private', '1 b c d p 6');
    assert.equal(await program(), held, 'Typing notes must not trigger cuts');
    assert.match(await page.$eval('#pm', (el) => el.textContent), /velocity/i);
    await page.click('#reports');
    await page.waitForFunction(() =>
      document.querySelector('#recap').textContent.includes('Earlier'),
    );
    assert.doesNotMatch(await page.$eval('#recap', (el) => el.textContent), /Future/);
    await page.click('#library');
    await page.click('[data-tab=graphics]');
    await page.type('#headline', 'Preview 1');
    await page.select('#side', 'left');
    await page.click('#labels');
    assert.equal(await program(), held, 'Graphics must stay in Preview until Take');
    await page.click('[data-tab=settings]');
    assert.equal(await page.$$eval('#bindings select', (els) => els.length), 9);
    await page.select('#bindings select', 'safe');
    await page.click('[data-layout=director]');
    await page.waitForSelector('body.director');
    await page.waitForSelector('#back-to-radar', { visible: true });
    assert.equal(
      await page.$eval('#back-to-radar', (a) => a.hash),
      '#goto=KFWS,-96.78,32.91,10.65,2019-10-21T02:13:06Z,VEL,0',
    );
    slow = true;
    await page.reload({ waitUntil: 'domcontentloaded' });
    await page.waitForSelector('#take:enabled', { timeout: 10000 });
    await checkDefault();
    assert.equal(await page.$eval('#bindings select', (el) => el.value), 'safe');
    assert.match(await page.$eval('#reason', (e) => e.textContent), /Warnings unavailable/);
    assert.equal(await page.$eval('#count', (e) => e.textContent), '—');
    slow = false;
    await page.click('#retry');
    await page.waitForSelector('#events .focus');
    assert.equal(await page.$eval('#count', (e) => e.textContent), '1');
    await page.setViewport({ width: 390, height: 844, hasTouch: true, isMobile: true });
    await page.waitForSelector('#back-to-radar', { visible: true });
    await page.waitForSelector('#take:enabled');
    await page.tap('[data-tab=radar]');
    await page.waitForSelector('#radar:not([hidden])');
    await page.tap('[data-tab=radar]');
    await page.waitForSelector('#radar[hidden]');
    await page.tap('[data-tool=pen]');
    await page.$eval('#pv', (c) => c.scrollIntoView({ block: 'center' }));
    const { x, y } = await page.$eval('#pv', (c) => {
      const r = c.getBoundingClientRect();
      return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
    });
    const beforeDrawing = await program();
    // A pen stroke across multiple frames, ending at rest rather than as a fling.
    const stroke = await page.touchscreen.touchStart(x, y);
    for (let i = 1; i <= 5; i++) {
      await page.evaluate(() => new Promise(requestAnimationFrame));
      await stroke.move(x + 10 * i, y + 3 * i);
    }
    await new Promise((resolve) => setTimeout(resolve, 150));
    await stroke.end();
    await page.waitForSelector('#undo:enabled', { timeout: 4000 });
    await page.tap('#undo');
    await page.waitForSelector('#undo:disabled', { timeout: 4000 });
    assert.equal(await program(), beforeDrawing, 'Touch edits must remain private');
    await page.goto('about:blank');
    await page.goto(base + '/#site=KFWS&scan=live&product=REF&tilt=0');
    await page.waitForFunction(
      () => document.querySelector('#ready').textContent === 'Check source time',
    );
    await checkDefault();
    assert.equal(await page.$eval('#take', (e) => e.disabled), true);
    assert.match(await page.$eval('#back-to-radar', (a) => a.hash), /^#goto=KFWS,[^,]+,[^,]+,9,REF,0$/);
    assert.match(await page.$eval('#gm', (e) => e.textContent), /Standby/);
    assert.deepEqual(errors, []);
    console.log(
      'Presenter defaults, reports, graphics, hotkeys, touch, source recovery and stale live handoff passed.',
    );
  } finally {
    await page.close();
  }
}
