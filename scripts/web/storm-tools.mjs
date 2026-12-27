import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import {installUiTargets, targetPoint} from './fixtures/ui.mjs';
import {fixtureRadar} from './fixtures/radar.mjs';

const base = new URL(process.env.HOOKECHO_BASE_URL || 'http://127.0.0.1:8773/');
base.hash = 'goto=KTLX,-97.51,35.47,8';
// All alerts are local test fixtures. Never play audio or write to a real profile.
const alert = (event, lon, county) => ({
  type: 'Feature',
  geometry: {type: 'Polygon', coordinates: [[[lon,35.3],[lon+0.3,35.3],[lon+0.3,35.6],[lon,35.6],[lon,35.3]]]},
  properties: {id: 'urn:fixture:'+county, event, areaDesc: 'Test area '+county, geocode: {UGC:[county]},
    sent: new Date(Date.now()-60000).toISOString(), expires: new Date(Date.now()+1800000).toISOString(),
    status: 'Actual', urgency: 'Immediate', severity: 'Extreme', certainty: 'Observed'},
});
const collection = features => ({status:200,contentType:'application/geo+json',
  body:JSON.stringify({type:'FeatureCollection',features})});
const delay = ms => new Promise(done => setTimeout(done, ms));
const browser = await puppeteer.launch({executablePath:process.env.CHROME_BIN,
  headless:true, args:['--mute-audio','--no-sandbox','--disable-dev-shm-usage','--enable-unsafe-swiftshader','--use-gl=angle','--use-angle=swiftshader']});
try {
  for (const tag of process.argv.length > 2 ? process.argv.slice(2) : ['desk','phone']) {
    const phone = tag === 'phone', ctx = await browser.createBrowserContext(), page = await ctx.newPage();
    const width = phone ? 393 : 1392, height = phone ? 852 : 960;
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    page.on('console', m => { if (/panicked at|unreachable executed/i.test(m.text())) errors.push(m.text().slice(0,240)); });
    await page.setViewport({width,height,isMobile:phone,hasTouch:phone});
    await page.setBypassServiceWorker(true);
    await installUiTargets(page);
    await page.evaluateOnNewDocument(() => {
      Object.defineProperty(navigator,'gpu',{value:undefined});
      window.addEventListener('beforeinstallprompt',e=>e.stopImmediatePropagation(),true);
      localStorage.setItem('hookecho-settings',JSON.stringify({setup_done:true,seeded_workspaces:true,
        default_site:'KTLX',radar_workspace:true,ui_scale:1,mute_alerts:true}));
    });
    const snap = async name => {
      await delay(480);
      if (process.env.SCREENSHOTS) await page.screenshot({path:process.env.SCREENSHOTS+'/storm-tools-'+tag+'-'+name+'.png'});
      console.log(tag, name);
    };
    const tap = async (x,y) => {
      assert(x>=0 && x<width && y>=0 && y<height, 'Offscreen control at '+x+','+y);
      if (phone) await page.touchscreen.tap(x,y);
      else { await page.mouse.move(x,y); await delay(80); await page.mouse.click(x,y,{delay:80}); }
      await delay(320);
    };
    const click = async name => {
      await targetPoint(page,name);
      await delay(220);
      const {x,y} = await targetPoint(page,name);
      await tap(x,y);
    };
    const drag = async (a,b,c,d) => {
      const x = n=> Math.round(width*n), y = n=>Math.round(height*n);
      if (phone) await page.touchscreen.touchStart(x(a),y(b));
      else {await page.mouse.move(x(a),y(b)); await page.mouse.down();}
      await delay(80);
      for(let i=1;i<=8;i++) {
        const pt=[x(a+(c-a)*i/8),y(b+(d-b)*i/8)];
        if (phone) await page.touchscreen.touchMove(...pt); else await page.mouse.move(...pt);
        await delay(35);
      }
      if (phone) await page.touchscreen.touchEnd(); else await page.mouse.up();
      await delay(370);
    };
    try {
      const watch = alert('Tornado Watch',-97.6,'OKC087');
      const vtec = date => date.toISOString().replace(/[-:]/g,'').slice(2,13)+'Z';
      const end = vtec(new Date(watch.properties.expires));
      watch.properties.parameters = {VTEC:[`/O.NEW.KOUN.TO.A.0255.${vtec(new Date())}-${end}/`]};
      const watchTime = end.slice(4).replace('T','');
      const watchRequests = [];
      const counts = await fixtureRadar(page, {
        emptyOverlays:true, loopFrames:true, vector:true,
        vectorResponse: () => ({status:200, contentType:'application/json',
          body:JSON.stringify({tiles:[base.origin+'/vector-fixture/{z}/{x}/{y}.pbf']})}),
        watchResponse: url => {
          watchRequests.push(url.pathname);
          return url.pathname.endsWith('.gif')
            ? {status:200,contentType:'image/gif',body:Buffer.from('R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==','base64')}
            : {status:200,contentType:'text/html',body:`WW 255 TORNADO OK 010000Z - ${watchTime}\n`};
        },
        alertsResponse: () => collection([watch,alert('Tornado Warning',-97.60,'OKC027'),
          alert('Severe Thunderstorm Warning',-97.85,'OKC109'), alert('Flash Flood Warning',-85.5,'TNC001')]),
        warningArchiveResponse: () => collection([]),
      });
      await page.goto(base.href,{waitUntil:'domcontentloaded'});
      const openTools = async () => {
        if (phone) await click('More tools');
        await click(phone ? 'Map tools' : 'Quick map tools');
      };
      const openMonitor = async () => {
        if (phone) await click('More tools');
        await click(phone ? 'Controls' : 'Map controls');
        await click('Monitor mode');
      };
      await targetPoint(page,phone ? 'More tools' : 'Edit top bar');
      await openTools();
      for (const name of ['Pen','Circle','Arrow','Measure','Storm track','Identify']) await targetPoint(page,name);
      const controls = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
      if (phone) {
        assert(!controls['More tools'], 'Drawing should free the map from the phone dock');
      } else {
        const [tools] = controls['Edit top bar'];
        assert(tools.y >= 44 && tools.y < 110 && tools.w >= 44 && tools.h >= 44, 'Customize stays reachable in Clearline');
      }
      for (const name of ['Pen','Circle','Arrow','Measure','Storm track','Identify','Done drawing']) {
        const [button] = controls[name];
        assert(button.w >= 44 && button.h >= 44, name+' has a full touch target');
      }
      if (!phone) {
        const {x,y} = await targetPoint(page,'Measure');
        await page.mouse.move(x,y);
        await delay(800);
        await snap('hover');
      }
      const [done] = controls['Done drawing'];
      assert(done.y + done.h < height && (phone || done.y > controls['Edit top bar'][0].y + 44), 'The palette clears the launcher');
      if (phone) {
        // Keep all seven controls reachable even on a narrow phone.
        await page.setViewport({width:280,height:640,isMobile:true,hasTouch:true});
        await page.waitForFunction(() => {
          const c = globalThis.__hookechoUiTargets.controls;
          return ['Pen','Circle','Arrow','Measure','Storm track','Identify','Done drawing'].every(name => {
            const b = c[name]?.[0];
            return b?.x >= 0 && b.x + b.w <= 280 && b.w >= 44 && b.h >= 44;
          });
        }, {timeout:5000});
        await page.setViewport({width,height,isMobile:true,hasTouch:true});
        await page.waitForFunction(() => globalThis.__hookechoUiTargets.controls['Done drawing']?.[0].x > 280);
      }
      if (phone) await click('Done drawing');
      else await openTools();
      await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls['Done drawing']);
      await openTools();
      await click('Arrow'); await click('Gold'); await drag(.17,.53,.44,.39);
      await targetPoint(page,'Clear map drawings');
      await click('Circle'); await click('Red'); await drag(.52,.36,.63,.36);
      await click('Pen'); await click('Blue'); await drag(.22,.30,.34,.36);
      await snap('draw');
      await click('Undo'); await click('Redo');
      await click('Clear map drawings');
      await click('Measure');
      // The desktop source and tilt selectors cover the upper left of the map.
      // Start below those controls and check the first tap registered a point.
      await tap(width*.28,height*.43);
      await targetPoint(page,'Clear map drawings');
      if (!phone) {
        await page.mouse.move(width*.43,height*.34);
        await snap('preview');
      }
      await tap(width*.43,height*.34);
      await targetPoint(page,'Clear map drawings');
      await snap('measure');
      await click('Storm track'); await click('30 min');
      await tap(width*.36,height*.34);
      await tap(width*.42,height*.29);
      await snap('track');
      await click('Clear map drawings');
      await click('Identify'); await tap(width*.42,height*.32); await delay(1600);
      await snap('identify');
      await click('Done drawing');
      await targetPoint(page,phone ? 'More tools' : 'Edit top bar');
      await targetPoint(page,phone ? 'Legend settings' : 'Adjust station gate filter');
      await click('Layers');
      for(const name of ['Storm tracks','Cameras','Surface obs','Satellite','Tropical','Rotation signatures']) await targetPoint(page,name);
      await click('Storm tracks'); await snap('storm');
      await click('Cameras'); await snap('cameras');
      await click('Toggle Cameras');
      await click('Rotation signatures'); await snap('rotation');
      await click('Close Layers');
      await openMonitor();
      await targetPoint(page,'Exit monitor');
      await click('Monitor temperature'); await click('Monitor temperature');
      await click('Follow alerts');
      await click('Pause cards'); await targetPoint(page,'Resume cards');
      await click('Next alert');
      await snap('monitor');
      await click('Exit monitor'); await targetPoint(page,phone ? 'Layers' : 'Edit top bar');
      await targetPoint(page,phone ? 'More tools' : 'Edit top bar');
      await snap('restored');
      await click('Open weather alerts');
      await targetPoint(page,'Read Tornado Warning');
      await snap('dashboard');
      await click('Alert area'); await targetPoint(page,'Saved places');
      await click('All loaded');
      await click('Flash flood warnings');
      await targetPoint(page,'Read Flash Flood Warning');
      await click('Tornado warnings');
      await click('Read Tornado Warning');
      await targetPoint(page,'All alerts');
      await snap('bulletin');
      if (!phone) {
        // A busy map can fill Chrome's Resource Timing buffer before this click.
        // Observe a new archive request from the fixture, not an earlier map load.
        const beforeHistory = counts.warningArchiveRequests.length;
        await click('Storm history');
        for (let i = 0; i < 120 && counts.warningArchiveRequests.length === beforeHistory; i++) {
          await delay(100);
        }
        assert(counts.warningArchiveRequests.length > beforeHistory, 'Opening storm history requests archived warnings');
        await snap('history');
        assert.deepEqual(watchRequests, [], 'No watch downloads before opening a watch');
        await click('All alerts'); await click('Watch');
        await click('Read Tornado Watch');
        await targetPoint(page,'Save SPC watch graphic');
        assert(watchRequests.some(path=>path.endsWith('ww0255_radar_init.gif')));
        await snap('watch');
      }
      await click('Close alert panel');
      await openMonitor();
      await click('Open monitor bulletin');
      await targetPoint(page,'All alerts');
      assert.deepEqual(errors,[]);
      console.log(tag,'passed');
    } catch (e) {
      await snap('failure').catch(()=>{});
      console.error(tag, e.message, errors);
      process.exitCode=1;
    } finally {await ctx.close();}
  }
} finally {await browser.close();}
