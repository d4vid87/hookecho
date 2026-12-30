// Run against a local HookEcho --serve instance. By default, model requests
// fail offline. HOOKECHO_LIVE_MODELS=1 checks live reflectivity, precipitation
// and a temperature sample. Use HOOKECHO_LIVE_MODELS=all for every pairing.
import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import {fixtureRadar} from './fixtures/radar.mjs';
import {installUiTargets, settledTarget, targetPoint} from './fixtures/ui.mjs';

const base = new URL(process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:4357/');
base.hash = 'goto=KTLX,-106.4,35.47,6';
const all = process.env.HOOKECHO_LIVE_MODELS === 'all';
const live = all || process.env.HOOKECHO_LIVE_MODELS === '1';
const models = {
  HRRR: 'Hrrr', RRFS: 'Rrfs', GFS: 'Gfs', ECMWF: 'Ecmwf',
  'GEFS mean': 'GefsMean', 'EPS mean': 'EpsMean',
};
const shots = process.env.MODEL_SHOTS;
const browser = await puppeteer.launch({
  headless: true, executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox','--enable-unsafe-swiftshader','--use-gl=angle','--use-angle=swiftshader'],
});
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
try {
  for (const phone of [false, true]) {
    const context = await browser.createBrowserContext();
    const page = await context.newPage();
    const errors = [], requests = [];
    page.on('pageerror', e => errors.push(e.message));
    page.on('console', message => {
      if (live && /forecast.*failed|forecast.*Selection/i.test(message.text())) console.log(message.text().slice(0,200));
    });
    await page.setViewport(phone ? {width: 390, height: 844, isMobile: true, hasTouch: true}
      : {width: 1392, height: 900});
    await page.setBypassServiceWorker(true);
    await installUiTargets(page);
    await page.evaluateOnNewDocument(() => {
      if (location.protocol === 'about:') return;
      Object.defineProperty(navigator, 'gpu', {value: undefined});
      if (!localStorage.getItem('hookecho-settings')) {
        localStorage.setItem('hookecho-settings', JSON.stringify({setup_done: true}));
      }
    });
    if (live) {
      page.on('request', req => {
        if (/noaa-(?:hrrr|rrfs|gfs|gefs)|ecmwf-open-data/.test(req.url())) requests.push(req.url());
      });
    } else await fixtureRadar(page, {
      emptyOverlays: true, vector: true, loopFrames: true,
      vectorResponse: () => ({status:200,contentType:'application/json',
        body: JSON.stringify({tiles:[base.origin+'/fixture/{z}/{x}/{y}.pbf']})}),
      modelResponse: url => {
        requests.push(url.href);
        return {status:404,headers:{'Access-Control-Allow-Origin':'*'},body:'unavailable'};
      },
    });
    const prefs = (slot, label, product, on = true, hour = 6) => page.waitForFunction((slot, model, product, on, hour) => {
      const p = JSON.parse(localStorage.getItem('hookecho-settings')).weather_layers?.[slot];
      return p?.forecast_model === model && p.model_product === product && p.models === on && p.model_hour === hour;
    }, {timeout: 16000}, slot, models[label], product, on, hour);
    const picture = async name => {
      if (shots) await page.screenshot({path:shots+'/'+(phone?'phone':'desktop')+'-'+name+'.png'});
    };
    const tap = async (name, settleMs = 320) => {
      if (settleMs) {
        await targetPoint(page, name);
        await sleep(settleMs);
      }
      const {x,y} = await targetPoint(page, name);
      assert(x > 0 && x < page.viewport().width && y > 0 && y < page.viewport().height, name);
      if (phone) await page.touchscreen.tap(x,y);
      else await page.mouse.click(x,y,{delay:70});
      await sleep(380);
    };
    // Wait for the new selection to stick before checking the status. A valid
    // frame from the previous model or variable must not satisfy the test.
    const forecast = async (label, product) => {
      await prefs(0, label, product);
      if (!live) return;
      await page.waitForFunction(() => {
        const controls = globalThis.__hookechoUiTargets.controls;
        return controls['Model valid time'] || controls['Model unavailable'];
      }, {timeout:110000});
      await picture(label + '-' + product);
      assert(await page.evaluate(() => !!globalThis.__hookechoUiTargets.controls['Model valid time']),
        label + ' ' + product + ' F6 unavailable');
      if (label === 'ECMWF') assert(requests.some(u => u.includes('/ifs/0p1/oper/') && u.endsWith('-sfc.grib2')));
      console.log(label, product, 'F6 ready');
    };
    try {
      await page.goto(base.href, {waitUntil:'domcontentloaded'});
      // The first canvas frame exposes targets before the desktop toolbar
      // mounts. Wait for the actual control before sending the first click.
      await page.waitForSelector('#boot', {hidden:true, timeout:90000});
      if (!phone) await page.waitForSelector('#radar-desktop [data-tool]', {visible:true});
      const layers = await settledTarget(page, 'Layers');
      if (phone) await page.touchscreen.tap(layers.x, layers.y);
      else await page.mouse.click(layers.x, layers.y, {delay:70});
      await targetPoint(page, 'Models');
      await picture('layers');
      if (!live) assert.equal(requests.length, 0, 'Opening Layers should not load models');
      await tap('Models');
      await targetPoint(page,'Forecast hour');
      for (const label of Object.keys(models)) await targetPoint(page,label);
      for (const product of ['reflectivity','precipitation','temperature']) await targetPoint(page,'Model ' + product);
      await forecast('HRRR', 'Reflectivity');
      const firstModel = await page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).weather_layers[0]);
      assert.equal(firstModel.model_opacity, 80);
      assert.equal(firstModel.model_show_radar, false);
      await picture('editor');
      if (live) {
        // Exercise the model clock independently of radar autoplay. A request
        // for +7 is not enough: wait for its decoded frame on the map.
        const radarPlaying = await page.evaluate(() => !!globalThis.__hookechoUiTargets.controls['Pause radar loop']);
        if (radarPlaying) await tap('Pause radar loop');
        await targetPoint(page, 'Displaying forecast hour 6');
        await tap('Play model loop');
        await targetPoint(page, 'Pause model loop');
        await page.waitForFunction(() => globalThis.__hookechoUiTargets.controls['Displaying forecast hour 7'],
          {timeout:110000});
        await tap('Pause model loop', 0);
        await targetPoint(page, 'Play model loop');
        await sleep(1200);
        assert(await page.evaluate(() => !!globalThis.__hookechoUiTargets.controls['Displaying forecast hour 7']),
          'Pause must hold the displayed model frame');
        if (radarPlaying) {
          await targetPoint(page, 'Play radar loop');
          await tap('Play radar loop');
        }
        await tap('Previous forecast hour');
        await targetPoint(page, 'Displaying forecast hour 6');
        console.log('HRRR model loop advanced, paused and stepped back to +6 h');
        // The observation switch changes only the compositing of the map.
        for (const on of [true, false]) {
          await tap('Overlay observed radar');
          await page.waitForFunction(on => {
            const prefs = JSON.parse(localStorage.getItem('hookecho-settings')).weather_layers[0];
            return prefs.model_show_radar === on && prefs.model_product === 'Reflectivity' && prefs.models;
          }, {timeout:16000}, on);
        }
        await tap('Close Layers');
        await picture('reflectivity-map');
        await tap(phone ? 'Forecast model' : 'Edit model forecast');
      }
      if (!live) {
        await targetPoint(page,'Model unavailable');
        assert(!await page.evaluate(() => globalThis.__hookechoUiTargets.controls['Play model loop']),
          'An unavailable frame cannot start a forecast loop');
        await targetPoint(page,'Retry now');
        await picture('retry');
        const previous = requests.length;
        await tap('Retry now');
        for (let n = 0; n < 50 && requests.length === previous; n++) await sleep(100);
        assert(requests.length > previous, 'Retry must start a new request');
      }
      assert(requests.some(u=>u.includes('noaa-hrrr-') && u.endsWith('f06.grib2.idx')));
      if (live && !phone) {
        for (const label of ['RRFS', 'GFS']) {
          await tap(label);
          await forecast(label, 'Reflectivity');
        }
      } else {
        await tap('Model precipitation');
        await forecast('HRRR', 'Precipitation');
        await tap('Model reflectivity');
        await forecast('HRRR', 'Reflectivity');
      }
      if (!live || !phone) {
        // Switching to a model with estimated dBZ must preserve the product.
        await tap('ECMWF');
        await forecast('ECMWF', 'Reflectivity');
        await tap('Model precipitation');
        await forecast('ECMWF', 'Precipitation');
        for (const label of live ? ['GEFS mean', 'EPS mean', 'GFS', 'RRFS', 'HRRR'] : ['HRRR']) {
          await tap(label);
          await forecast(label, 'Precipitation');
        }
      }
      await tap('Model temperature');
      await forecast('HRRR', 'Temperature');
      if (all && !phone) {
        for (const label of Object.keys(models).slice(1)) {
          await tap(label);
          await forecast(label, 'Temperature');
        }
      }
      await tap('Close Layers');
      await picture('map');
      await tap(phone ? 'Forecast model' : 'Edit model forecast');
      await tap('RRFS');
      await tap('Next forecast hour');
      await prefs(0, 'RRFS', 'Temperature', true, 7);
      for (let n = 0; n < 50 && !requests.some(u => u.includes('f007')); n++) await sleep(100);
      assert(requests.some(u=>u.includes('noaa-rrfs-') && u.includes('f007')));
      await tap('GEFS mean');
      await prefs(0, 'GEFS mean', 'Temperature');
      await tap('Hide model layer');
      await targetPoint(page,'Toggle Models');
      await prefs(0, 'GEFS mean', 'Temperature', false);
      await tap('Close Layers');
      if (!live) {
        for (const [slot, view] of [[1, 'National Overview'], [2, 'Quad Pane']]) {
          if (!phone) await tap(view);
          else if (slot === 1) {
            await tap('More tools');
            await tap('National');
          } else {
            await tap('Local radar');
            await tap('Compare');
            await tap('Four panes');
          }
          await tap('Layers');
          await tap('Models');
          await targetPoint(page, 'Forecast hour');
          // Phone Compare adds panes to the existing local workspace.
          const selection = phone && slot === 2
            ? [0, 'GEFS mean', 'Temperature'] : [slot, 'HRRR', 'Reflectivity'];
          await prefs(...selection);
          // The bottom-anchored editor settles after its content height is
          // measured. Let the next passes reposition the back button.
          await page.evaluate(() => new Promise(resolve =>
            requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
          await tap('All layers');
          await tap('Toggle Models');
          await prefs(...selection, false);
          await tap('Close Layers');
        }
        if (phone) {
          await tap('Choose panes');
          await tap('Single pane');
        } else await tap('Local radar');
      }
      await tap('Layers');
      await tap('Models');
      await prefs(0, 'GEFS mean', 'Temperature');
      await page.goto('about:blank');
      const beforeReload = requests.length;
      await page.goto(base.href, {waitUntil:'domcontentloaded'});
      await tap(phone ? 'Forecast model' : 'Edit model forecast');
      await forecast('GEFS mean', 'Temperature');
      if (!live) {
        await targetPoint(page, 'Model unavailable');
        assert(requests.slice(beforeReload).some(u => u.includes('/geavg.') && u.endsWith('f006.idx')),
          'Reload must request the saved GEFS mean forecast hour');
      }
      if (phone && !live) {
        // Reel's forecast deck shares the same clock as the Models editor,
        // including sparse ensemble leads and a failed initial download.
        await tap('Close Layers');
        await tap('Switch interface');
        await tap('Reel');
        for (const hour of [0, 3, 6, 9, 12]) await targetPoint(page, 'Forecast hour ' + hour);
        await tap('Forecast hour 9');
        await prefs(0, 'GEFS mean', 'Temperature', true, 9);
        await tap('Change model speed');
        await tap('Radar');
        await prefs(0, 'GEFS mean', 'Temperature', false, 9);
        await targetPoint(page, 'Change radar speed');
        await tap('Forecast');
        await prefs(0, 'GEFS mean', 'Temperature', true, 9);
        await tap('Previous forecast hour');
        await prefs(0, 'GEFS mean', 'Temperature');
      }
      assert.deepEqual(errors, []);
      console.log(phone ? 'Phone' : 'Desktop', 'model layer passed');
    } catch (e) {
      await picture('error');
      console.error(errors, requests.slice(-4));
      throw e;
    } finally {
      await context.close();
    }
  }
} finally {
  await browser.close();
}
