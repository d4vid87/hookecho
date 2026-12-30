// Opt in to the network run to verify real provider intervals and decoding.
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import {fixtureRadar} from './fixtures/radar.mjs';
import {installUiTargets, clickTarget} from './fixtures/ui.mjs';

const live = process.env.HOOKECHO_LIVE_MODELS === '1';
const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:44931/';
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox','--enable-unsafe-swiftshader','--use-gl=angle','--use-angle=swiftshader'],
});
try {
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', e => errors.push(e.message));
  await installUiTargets(page);
  await page.setBypassServiceWorker(true);
  await page.setViewport({width: 1468, height: 1000});
  await page.evaluateOnNewDocument(() => {
    localStorage.setItem('hookecho-settings', JSON.stringify({
      setup_done:true, default_site:'KFWS', seeded_workspaces:true, mute_alerts:true,
    }));
  });
  if (!live) await fixtureRadar(page, {emptyOverlays:true, vector:true, appOrigin:new URL(base).origin,
    vectorResponse: () => ({status:200, contentType:'application/json',
      body:JSON.stringify({tiles:[new URL(base).origin+'/vector-fixture/{z}/{x}/{y}.pbf']})}),
    modelResponse: () => ({status:404, headers:{'Access-Control-Allow-Origin':'*'}, body:'No run available'}),
  });
  await page.goto(base+'#goto=KFWS,-97,32,7');
  const click = name => clickTarget(page, name);
  const selected = name => page.waitForFunction(n =>
    document.querySelector('.rn-models [aria-pressed=true]')?.textContent === n, {}, name);
  async function checkHeader() {
    await page.waitForSelector('.rn-line', {visible:true});
    assert.equal(await page.$('.rn-panel'), null, 'default controls leave the map clear');
    assert(await page.evaluate(() => {
      const row = document.querySelector('.rn-line');
      const map = document.querySelector('.rn').getBoundingClientRect();
      return row.scrollWidth <= row.clientWidth + 1 &&
        row.getBoundingClientRect().bottom <= map.top + 1;
    }), 'National controls fit above the map');
    await page.click('.rn-product');
    await page.waitForSelector('.rn-dropdown .rn-scale', {visible:true});
    await page.keyboard.press('Escape');
    await page.waitForSelector('.rn-dropdown', {hidden:true});
  }
  await page.waitForSelector('#radar-desktop [data-tool]');
  assert.equal(await page.$('.rd-workspace, .rn'), null, 'Midnight launches on the regular radar');
  await click('National Overview');
  await selected('Live radar');
  await checkHeader();
  await page.click(".rr-start");
  await page.waitForSelector('.rd-national .rn-line', {visible:true, timeout:7000});
  await page.waitForSelector('.rd-rail-slot .rn-rail', {visible:true, timeout:5000});
  assert.equal(await page.$$eval('.rn-rail', nodes=>nodes.length),1);
  await page.select('[aria-label="Move Playback"]','drawer-bottom');
  await page.waitForSelector('#radar-desktop .rn-rail', {visible:true, timeout:5000});
  await page.click('[title="Undo layout change"]');
  await page.waitForSelector('.rd-rail-slot .rn-rail', {visible:true, timeout:5000});
  await page.click('.rd-cancel');
  await page.waitForSelector(".rr-start");
  await page.keyboard.down("Alt");
  // Closing the dock can replace the first Alt overlay as the canvas resizes.
  await page.locator('[data-part="Logo"]').click();
  await page.keyboard.up("Alt");
  await page.waitForSelector('[data-part="National controls"]',{timeout:4000});
  await page.waitForSelector('[data-part="Model playback"]',{timeout:4000});
  const railTop=()=>page.$eval(".rn-rail",node=>node.getBoundingClientRect().top);
  const before=await railTop();
  await page.select('[aria-label="Selected control"]',"Model playback");
  await page.keyboard.down("Shift");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.up("Shift");
  await page.waitForFunction(old=>document.querySelector(".rn-rail").getBoundingClientRect().top<old-6,{timeout:3000},before);
  await page.keyboard.press("Escape");
  await page.waitForSelector(".rr-start");
  assert.ok(Math.abs(await railTop()-before)<1);

  for (const name of ['Weather legend','Close weather legend','Collapse national controls','Expand national controls']) {
    await click(name);
  }
  for (const name of ['Jet stream','Fronts and pressure']) {
    for (const on of [false,true]) {
      // The switch reflects the next radar render, which can lag the click
      // while the first national grids are decoding.
      const control = '[data-target="' + name + '"]';
      await page.click(control);
      await page.waitForSelector(control + '[aria-checked="' + on + '"]', {visible:true, timeout:5000});
    }
  }
  for (const name of ['HRRR','Euro','GFS','RRFS','GEFS','EPS']) {
    await click(name+' forecast');
    await selected(name);
    const product = () => page.$eval('.rn-product b', el => el.textContent);
    const description = () => page.$eval('.rn-product small', el => el.textContent);
    const estimated = ['Euro','GEFS','EPS'].includes(name);
    const expected = estimated ? 'Estimated reflectivity' : 'Simulated reflectivity';
    assert.equal(await product(), expected, name+' should open reflectivity');
    assert.match(await description(), /· dBZ$/, name+' should use reflectivity units');
    await page.waitForSelector('.rn-play[aria-label="Pause loop"]');
    assert.equal(await page.$('[data-target="Jet stream"]'),null);
    if (live) {
      const lead = () => page.$eval('.rn-clock strong', e => e.textContent);
      await page.waitForSelector('.rn-range',{timeout:90000});
      const first = await lead();
      await page.waitForFunction(start=>document.querySelector('.rn-clock strong')?.textContent !== start,
        {timeout:90000}, first);
      assert.equal(await product(), expected);
      const label = await description();
      assert.match(label, estimated ? /· (Surface|[36] h avg) · dBZ$/ : /· Composite · dBZ$/);
      console.log(name, first, '→', await lead(), label);
      await page.click('.rn-range');
      await page.waitForFunction(()=>+document.querySelector('.rn-slider input').max > 6);
    } else {
      await page.waitForSelector('.rn-retry');
      await page.click('.rn-product');
      const info = await page.$eval('.rn-dropdown', e=>e.textContent);
      assert.equal(info.includes('Marshall–Palmer'), estimated);
      await page.keyboard.press('Escape');
    }
    await click('Pause loop');
    await page.waitForSelector('.rn-play[aria-label="Play loop"]');
    if (live && name === 'HRRR') {
      const paused = await page.$eval('.rn-clock strong', e=>e.textContent);
      for (const speed of ['2×', '0.5×', '1×']) {
        await page.click('.rn-rate');
        await page.waitForFunction(rate=>document.querySelector('.rn-rate')?.textContent === rate, {}, speed);
      }
      assert.equal(await page.$eval('.rn-clock strong', e=>e.textContent), paused, 'Changing speed must respect pause');
      await click('Play loop');
      await page.waitForFunction(hour=>document.querySelector('.rn-clock strong')?.textContent !== hour,
        {timeout:90000}, paused);
      await click('Pause loop');
      await page.waitForSelector('.rn-play[aria-label="Play loop"]');
    }
    const ticks = await page.$$eval('.rn-scale span', list=>list.map(e=>e.getBoundingClientRect().toJSON()));
    assert(ticks.length>1 && ticks.every((v,i)=>!i || v.left>=ticks[i-1].right),name+' scale labels overlap');
  }
  if (!live) {
    // Retry must keep an explicitly chosen forecast hour and the paused state.
    await click('GFS forecast');
    await selected('GFS');
    await click('Later frame');
    await page.waitForFunction(() => document.querySelector('.rn-clock strong')?.textContent === '+7h'
      && document.querySelector('.rn-retry'));
    await Promise.all([
      page.waitForRequest(req => req.url().endsWith('f007.idx')),
      click('Retry national data'),
    ]);
    await page.waitForSelector('.rn-retry');
    assert.equal(await page.$eval('.rn-clock strong', e=>e.textContent), '+7h');
    assert(await page.$('.rn-play[aria-label="Play loop"]'), 'Retry respects pause');
    assert.equal(await page.$eval('.rn-product b', el=>el.textContent), 'Simulated reflectivity');
    await click('Play loop');
    await page.waitForSelector('.rn-play[aria-label="Pause loop"]');
    await page.waitForSelector('.rn-retry');
    await click('Retry national data');
    await page.waitForSelector('.rn-retry');
    assert(await page.$('.rn-play[aria-label="Pause loop"]'), 'Retry preserves pending autoplay');
  }
  await click('Live radar');
  await selected('Live radar');
  await page.waitForSelector('[data-target="Jet stream"]');
  assert.equal(await page.$eval('.rn-product b', el=>el.textContent), 'Reflectivity');
  if (!live) {
    await page.evaluate(() => localStorage.setItem('hookecho-dock-active-v1:', 'focus'));
    const url = new URL(page.url());
    url.searchParams.set('dock','');
    await page.goto(url.href);
    await page.waitForSelector('.rd-workspace header .rn-line');
    await page.click('#flexlayout-tabbutton-dock-Views');
    await page.waitForSelector('.rd-workspace header .rd-live');
    await checkHeader();
    await click('Weather legend');
    await click('Close weather legend');
    await page.setViewport({width:820,height:800});
    await page.waitForFunction(() => document.querySelector('.rn')?.getBoundingClientRect().width <= 820);
    await checkHeader();
  }
  assert.deepEqual(errors,[]);
  console.log('National overview passed',live?'live':'offline');
} finally {
  await browser.close();
}

