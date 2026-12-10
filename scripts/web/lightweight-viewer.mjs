import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import {fixtureRadar} from './fixtures/radar.mjs';
import {installUiTargets, targetPoint} from './fixtures/ui.mjs';

const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:8773/';
const warning = {
  type: 'Feature',
  geometry: {type: 'Polygon', coordinates: [[[-99, 35], [-91, 35], [-91, 42], [-99, 42], [-99, 35]]]},
  properties: {id: 'urn:fixture:lightweight-national', event: 'Tornado Warning', areaDesc: 'National map fixture',
    sent: new Date(Date.now() - 60000).toISOString(), expires: new Date(Date.now() + 1800000).toISOString(),
    status: 'Actual', urgency: 'Immediate', severity: 'Extreme', certainty: 'Observed'},
};
const json = value => ({status: 200, contentType: 'application/geo+json', body: JSON.stringify(value)});
const sites = {KINX: [-95.5647, 36.1750], KTLX: [-97.2778, 35.3331], KFWS: [-97.3031, 32.5731]};

// The floating controls leave the central panel's map inset at eight points.
// Use the rendered camera, since a warning or station handoff can move it before the next tap.
async function mapPoint(page, [lon, lat]) {
  return page.evaluate(([lon, lat]) => {
    const frames = globalThis.__hookechoMapTrace.frames;
    const [, , , zoom, centerX, centerY, width, height] = frames.findLast(frame => frame[1] === 0);
    const controls = globalThis.__hookechoUiTargets.controls['Map controls'][0];
    const canvas = document.getElementById('hookecho');
    const rect = canvas.getBoundingClientRect();
    const worldHeight = 0.5 - Math.asinh(Math.tan(lat * Math.PI / 180)) / (2 * Math.PI);
    const scale = 256 * 2 ** zoom;
    const x = 8 + width / 2 + ((lon + 180) / 360 - centerX) * scale;
    const y = 8 + height / 2 + (worldHeight - centerY) * scale;
    return {x: rect.left + x * controls.scale * rect.width / canvas.width,
      y: rect.top + y * controls.scale * rect.height / canvas.height};
  }, [lon, lat]);
}

// Drive the lower-right pane so linking is tested from a follower as well as on first entry.
async function zoomAnalysis(page, phone, direction) {
  const {width, height} = page.viewport();
  const x = Math.round(width * 0.8), y = Math.round(height * 0.65);
  const initial = await page.evaluate(() => readTestScene().workspace.panes[3].zoom);
  if (phone) {
    const session = await page.createCDPSession();
    const fingers = spread => [{x: x - spread, y, id: 1}, {x: x + spread, y, id: 2}];
    try {
      const start = direction > 0 ? 15 : 36;
      await session.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: fingers(start).slice(0, 1)});
      await session.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: fingers(start)});
      for (let step = 1; step <= 3; step++) {
        await page.evaluate(() => new Promise(requestAnimationFrame));
        await session.send('Input.dispatchTouchEvent', {type: 'touchMove', touchPoints: fingers(start + direction * step * 7)});
      }
      await page.evaluate(() => new Promise(requestAnimationFrame));
      await session.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
    } finally {
      await session.detach();
    }
  } else {
    await page.mouse.move(x, y);
    await page.mouse.wheel({deltaY: -direction * 180});
  }
  await page.waitForFunction((initial, direction) => {
    const {panes, active} = readTestScene().workspace;
    return active === 3 && (panes[3].zoom - initial) * direction > 0.03
      && panes.every(pane => pane.zoom === panes[3].zoom && pane.lon === panes[3].lon && pane.lat === panes[3].lat);
  }, {timeout: 15000}, initial, direction);
}

const browser = await puppeteer.launch({headless: true, executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader']});
try {
  for (const phone of [false, true]) {
    const context = await browser.createBrowserContext();
    try {
      const page = await context.newPage();
      await page.setViewport(phone ? {width: 393, height: 852, isMobile: true, hasTouch: true} : {width: 1280, height: 900});
      await page.setBypassServiceWorker(true);
      await installUiTargets(page);
      await page.evaluateOnNewDocument(() => {
        Object.defineProperty(navigator, 'gpu', {value: undefined});
        localStorage.setItem('hookecho-settings', JSON.stringify({
          setup_done: true, seeded_workspaces: true, default_site: 'KTLX',
          radar_feed: 'ArchiveOnly', radar_workspace: true, ui_scale: 1, mute_alerts: true,
          markers: [{id: 'home', name: 'Home', lat: 35.47, lon: -97.51, home: true}],
        }));
        globalThis.__hookechoMapTraceEnabled = true;
        globalThis.readTestScene = () => location.hash.startsWith('#scene=')
          ? JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))) : null;
      });
      const errors = [];
      const radarRequests = [];
      let mrmsRequests = 0;
      page.on('pageerror', error => errors.push(error.message));
      page.on('request', request => {
        const url = new URL(request.url());
        if (url.href.includes('nexrad-level2.s3.amazonaws.com') || url.href.includes('nexrad-level3.s3.amazonaws.com')) {
          radarRequests.push(decodeURIComponent(url.href));
        }
      });
      await fixtureRadar(page, {emptyOverlays: true, vector: true, loopFrames: true, outlooks: true,
        // The canned listing cannot decode a current Level III scan. Hold it while the
        // test confirms the site handoff, before the feed recovery can pick a nearby site.
        networkState: {delayLevel3BaseListingMs: 2500},
        vectorResponse: async () => ({
          status: 200, contentType: 'application/json',
          body: JSON.stringify({tiles: [base + 'vector-fixture/{z}/{x}/{y}.pbf']}),
        }),
        alertsResponse: () => json({type: 'FeatureCollection', features: [warning]}),
        mrmsResponse: () => {
          mrmsRequests++;
          return {status: 200, contentType: 'application/xml', body: '<ListBucketResult/>'};
        },
      });
      const afterPaint = () => page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const tap = async (x, y) => {
        await (phone ? page.touchscreen.tap(x, y) : page.mouse.click(x, y));
        await afterPaint();
      };
      const click = async name => {
        let point = await targetPoint(page, name);
        // A new dialog page can report its controls before the centered layout settles.
        await new Promise(resolve => setTimeout(resolve, 150));
        let stable = 0;
        for (let sample = 0; sample < 16 && stable < 2; sample++) {
          await afterPaint();
          const next = await targetPoint(page, name);
          stable = Math.hypot(next.x - point.x, next.y - point.y) < 0.5 ? stable + 1 : 0;
          point = next;
        }
        assert.equal(stable, 2, `${name} did not settle before input`);
        await tap(point.x, point.y);
      };
      const where = async (fn, ...args) => page.waitForFunction(fn, {timeout: 30000}, ...args);
      const drawer = async open => {
        await click('Map controls');
        await where(open => {
          const controls = globalThis.__hookechoUiTargets.controls;
          return open ? Boolean(controls['Local radar'])
            : !controls['Local radar'] && !controls['Back to map controls'] && !controls['Back to settings'];
        }, open);
      };
      const settings = async () => {
        await click('Settings');
        await targetPoint(page, 'Back to map controls');
      };
      const settingPage = async name => {
        await click(name);
        await targetPoint(page, 'Back to settings');
      };
      const mode = async name => {
        await drawer(true);
        // Keep a fresh trace across mode changes so pane 0 does not use an earlier layout.
        await page.evaluate(() => { globalThis.__hookechoMapTrace.frames.length = 0; });
        await click(name);
        await where(() => !globalThis.__hookechoUiTargets.controls['Local radar']);
      };
      const waitForNationalCamera = () => where(() => {
        const pane = readTestScene()?.workspace.panes[0];
        const frame = globalThis.__hookechoMapTrace?.frames.findLast(frame => frame[1] === 0);
        if (pane?.show_radar !== false || !frame) return false;
        const [, , , zoom, worldX, worldY] = frame;
        const lon = worldX * 360 - 180;
        const lat = Math.atan(Math.sinh(Math.PI * (1 - 2 * worldY))) * 180 / Math.PI;
        return Math.abs(pane.zoom - zoom) < 0.001 && Math.abs(pane.lon - lon) < 0.001
          && Math.abs(pane.lat - lat) < 0.001;
      });
      const tapMap = async coords => {
        if (!phone) {
          // Let the map pick up hover after the pointer leaves the floating controls.
          const point = await mapPoint(page, coords);
          await page.mouse.move(point.x, point.y);
        }
        await afterPaint();
        const {x, y} = await mapPoint(page, coords);
        await tap(x, y);
      };
      const selectSite = async (site, panes) => {
        const before = radarRequests.length;
        const requested = page.waitForRequest(request => {
          const url = decodeURIComponent(request.url());
          return (url.includes('nexrad-level2.s3.amazonaws.com') && url.includes(site))
            || (url.includes('nexrad-level3.s3.amazonaws.com') && url.includes(`${site.slice(1)}_N0`));
        });
        const selected = where((site, panes) => {
          const view = readTestScene()?.workspace;
          return view?.panes.length === panes && view.panes.every(pane => pane.site === site && pane.show_radar)
            && view.overlays_on.includes('RadarSites') && readTestScene()?.time_mode === 'live';
        }, site, panes);
        await Promise.all([tapMap(sites[site]), requested, selected]);
        assert(radarRequests.length > before, 'selecting a marker requested radar data');
      };
      const url = new URL(base);
      url.hash = 'goto=KTLX,-97.51,35.47,8';
      await page.goto(url.href, {waitUntil: 'domcontentloaded'});
      await targetPoint(page, 'Open weather alerts');
      await targetPoint(page, 'Show velocity');
      await targetPoint(page, 'Tornado Warning for your location');
      assert.equal(await page.evaluate(() => Boolean(globalThis.__hookechoUiTargets.controls['Local radar'])), false);
      await click('Open weather alerts');
      await targetPoint(page, 'Close alert panel');
      if (phone) {
        assert.equal(await page.evaluate(() => Boolean(globalThis.__hookechoUiTargets.controls['Map controls'])), false);
      }
      await click('Close alert panel');
      await where(() => !globalThis.__hookechoUiTargets.controls['Close alert panel']);
      await drawer(true);
      assert(await page.evaluate(() => Boolean(globalThis.__hookechoUiTargets.controls['Settings'])),
        'the Essentials Sheet opens with a separate Settings entry');
      for (const label of ['Radar sites', 'Find a location', 'Warning details']) {
        await targetPoint(page, label);
      }
      assert.equal(await page.evaluate(() => Boolean(globalThis.__hookechoUiTargets.controls['Saved locations'])), false,
        'saved places are managed in Find a location');
      const withoutSettings = () => page.evaluate(() => {
        const controls = globalThis.__hookechoUiTargets.controls;
        return ['Automatic radar source', 'Playback speed', 'Basemap', 'Mute warning tone']
          .every(name => !controls[name]);
      });
      assert(await withoutSettings(), 'Controls home shows actions without settings fields');
      await click('Find a location');
      await targetPoint(page, 'Home radius');
      await click('Edit Home');
      await targetPoint(page, 'Place name');
      await click('Back to locations');
      await targetPoint(page, 'View radar at Home');
      await click('Done');
      await where(() => !globalThis.__hookechoUiTargets.controls['Done']);
      await drawer(true);
      await settings();
      assert(await withoutSettings(), 'the Settings index shows categories without settings fields');
      await settingPage('Radar detail');
      for (const [button, level] of [['Use Level II radar', 'LevelII'], ['Use Level III radar', 'LevelIII'], ['Automatic radar source', 'Auto']]) {
        await click(button);
        await where(level => JSON.parse(localStorage.getItem('hookecho-settings')).radar_data_level === level, level);
      }
      await click('Back to settings');
      await settingPage('Playback');
      await click('Frames');
      for (const slider of ['Frame count', 'Playback speed', 'Hold newest scan']) {
        await targetPoint(page, slider);
      }
      await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).live_loop_minutes === null);
      await click('30 min');
      await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).live_loop_minutes === 30);
      await click('15 min');
      await click('Back to settings');
      await settingPage('Warning preferences');
      await targetPoint(page, 'Mute warning tone');
      await click('Back to settings');
      await click('Back to map controls');
      await targetPoint(page, 'Local radar');
      await drawer(false);
      await where(() => readTestScene()?.workspace.panes.length === 1);
      console.log(phone ? 'phone opens local radar' : 'desktop opens local radar');
      for (const on of [true, false]) {
        await click('MRMS mosaic');
        await where(on => readTestScene().workspace.panes[0].fields_on.includes('mrms.composite-reflectivity') === on, on);
      }
      const expectDay = day => where(day => readTestScene().filters.outlook_day === day, day);
      for (const day of [1, 2, 3]) {
        if (day !== 1) await click('SPC outlook day');
        await Promise.all([
          page.waitForResponse(response => new URL(response.url()).pathname.endsWith(`/day${day}otlk_cat.lyr.geojson`) && response.ok()),
          click(day === 1 ? 'SPC Outlook' : `SPC outlook Day ${day}`),
        ]);
        await expectDay(day);
        if (day === 1 && !phone) {
          const toggle = await targetPoint(page, 'SPC Outlook');
          const picker = await targetPoint(page, 'SPC outlook day');
          assert(Math.abs(toggle.y - picker.y) < 2, 'the SPC controls share one toolbar row on desktop');
        }
      }
      await click('SPC Outlook');
      await expectDay(0);
      await click('SPC Outlook');
      await expectDay(3);
      await click('SPC outlook day');
      await click('SPC outlook Day 1');
      await expectDay(1);
      await click('SPC Outlook');
      await expectDay(0);
      console.log('local MRMS toggles and SPC loads Days 1–3, remembers the day, and turns off in one tap');
      const localStation = await page.evaluate(() => readTestScene().workspace.panes[0].site);
      await mode('Analysis mode');
      await where(site => {
        const scene = readTestScene(), view = scene?.workspace;
        const products = ['Reflectivity', 'Velocity', 'CorrelationCoefficient', 'DifferentialReflectivity'];
        return view?.panes.length === 4 && view.link_cameras && view.link_times && scene.lock_source_frame
          && view.panes.every((pane, index) => pane.moment === products[index] && pane.site === site && !pane.srv
            && globalThis.__hookechoMapTrace?.frames.some(frame => frame[1] === index));
      }, localStation);
      await drawer(true);
      for (const label of ['Analysis products', 'Analysis MRMS', 'Analysis radar tools']) {
        await targetPoint(page, label);
      }
      await drawer(false);
      const previous = await targetPoint(page, 'Previous scan in linked panes');
      const play = await targetPoint(page, 'Play radar loop');
      const next = await targetPoint(page, 'Next scan in linked panes');
      assert(previous.x < play.x && play.x < next.x, 'The Analysis toolbar puts Play between the scan-step buttons');
      await click('Play radar loop');
      await targetPoint(page, 'Pause radar loop');
      await click('Pause radar loop');
      await targetPoint(page, 'Play radar loop');
      await zoomAnalysis(page, phone, 1);
      await zoomAnalysis(page, phone, -1);
      await click('Previous scan in linked panes');
      await where(() => {
        const scene = readTestScene();
        // Radial acquisition times can differ within one volume. The fixture contains
        // reflectivity and the dual-pol moments, but no velocity sweep.
        const sources = scene?.radar_sources;
        return scene?.time_mode === 'exact' && sources?.[0]?.object
          && [2, 3].every(i => sources[i]?.object === sources[0].object);
      });
      console.log('stepped the linked timeline');
      const {width, height} = page.viewport();
      const x = Math.round(width * 0.25), y = Math.round(height * 0.65);
      const initialLon = await page.evaluate(() => readTestScene().workspace.panes[2].lon);
      if (phone) {
        await page.touchscreen.touchStart(x, y);
        await afterPaint();
        for (const offset of [16, 32, 48]) {
          await page.touchscreen.touchMove(x + offset, y);
          await afterPaint();
        }
        await page.touchscreen.touchEnd();
      } else {
        await page.mouse.move(x, y);
        await afterPaint();
        await page.mouse.down();
        await afterPaint();
        for (const offset of [16, 32, 48]) {
          await page.mouse.move(x + offset, y);
          await afterPaint();
        }
        await page.mouse.up();
      }
      await where(lon => {
        const {panes, active} = readTestScene().workspace;
        return active === 2 && Math.abs(lon - panes[2].lon) > 0.001
          && panes.every(p => p.lon === panes[2].lon && p.lat === panes[2].lat && p.zoom === panes[2].zoom);
      }, initialLon);
      console.log('four storm products follow the same center and zoom through drags and zooms');
      await mode('National Overview');
      await where(() => {
        const view = readTestScene()?.workspace;
        return view?.panes.length === 1 && view.panes[0].show_radar === false && view.panes[0].fields_on.includes('mrms.composite-reflectivity')
          && view.overlays_on.includes('Fronts')
          && readTestScene()?.filters.outlook_day === 0;
      });
      console.log('national MRMS has surface analysis and starts with outlooks off');
      // Pick a point inside the synthetic warning, well away from any radar marker.
      await waitForNationalCamera();
      await tapMap([-92.4, 40.1]);
      await where(() => {
        const view = readTestScene()?.workspace;
        return view?.panes.length === 1 && view.panes[0].show_radar === true && view.panes[0].zoom > 3.5
          && readTestScene()?.time_mode === 'live';
      });
      console.log('warning tap opened live local radar');
      await selectSite('KINX', 1);
      console.log('local map marker switches the live radar');
      if (!phone) {
        await mode('Analysis mode');
        await where(() => readTestScene()?.workspace.panes.length === 4);
        await selectSite('KTLX', 4);
        console.log('Analysis map marker switches all four linked radars');
        await mode('National Overview');
        await waitForNationalCamera();
        await selectSite('KFWS', 1);
        console.log('national map marker opens the selected live radar');
      }
      await page.evaluate(() => { location.hash = 'goto=KTLX,-97.6,35.35,8,2013-05-20T20:38:33Z,bm:highway-spine'; });
      await where(() => readTestScene()?.time_mode === 'exact');
      await targetPoint(page, 'Go live');
      await tapMap([-98.4, 35.1]);
      assert.equal(await page.evaluate(() => Boolean(globalThis.__hookechoUiTargets.controls['Recent rainfall'])), false);
      const position = await page.evaluate(() => {
        const pane = readTestScene().workspace.panes[0];
        return [pane.site, pane.lon, pane.lat, pane.zoom];
      });
      // Use a paused archive scan so changes to the legend can only come from the palette.
      await where(() => readTestScene()?.radar_sources?.[0]?.object);
      await drawer(true);
      await settings();
      await settingPage('Display');
      const displayChoice = async (picker, option) => {
        const label = `${picker}: ${option}`;
        await click(picker);
        await targetPoint(page, label);
        // The popup measures its contents on the first frame before settling above the drawer.
        await afterPaint();
        await click(label);
        await where(label => !globalThis.__hookechoUiTargets.controls[label], label);
      };
      await displayChoice('Basemap', 'Light');
      await where(() => readTestScene().workspace.panes[0].basemap === 'light'
        && JSON.parse(localStorage.getItem('hookecho-settings')).basemap === 'light');
      await displayChoice('Basemap', 'Highway Spine');
      await where(() => readTestScene().workspace.panes[0].basemap === 'highway-spine'
        && JSON.parse(localStorage.getItem('hookecho-settings')).basemap === 'highway-spine');
      const legend = async () => {
        await afterPaint();
        return page.screenshot({clip: {x: 65, y: 17, width: width - 130, height: 3}, encoding: 'base64'});
      };
      const defaultLegend = await legend();
      await displayChoice('Rain intensity palette', 'Colorblind-safe (viridis)');
      await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).palettes.REF === 'builtin:Colorblind-safe (viridis)');
      const rainLegend = await legend();
      assert.notEqual(rainLegend, defaultLegend, 'the rain intensity legend recolors on the displayed scan');
      await displayChoice('Velocity palette', 'High contrast (velocity)');
      await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).palettes.VEL === 'builtin:High contrast (velocity)');
      assert.equal(await legend(), rainLegend, 'the velocity palette does not change rain intensity');
      await displayChoice('Rain intensity palette', 'Default');
      await where(() => !JSON.parse(localStorage.getItem('hookecho-settings')).palettes.REF);
      assert.equal(await legend(), defaultLegend, 'the default rain intensity palette is restored');
      await displayChoice('Velocity palette', 'Default');
      await where(() => !JSON.parse(localStorage.getItem('hookecho-settings')).palettes.VEL);
      await drawer(false);
      console.log('basemaps persist and per-product palettes recolor the displayed legend');

      await click('Go live');
      await where(() => readTestScene()?.time_mode === 'live' && !globalThis.__hookechoUiTargets.controls['Go live']);
      const livePosition = await page.evaluate(() => {
        const pane = readTestScene().workspace.panes[0];
        return [pane.site, pane.lon, pane.lat, pane.zoom];
      });
      assert.deepEqual(livePosition, position);
      console.log('archive returns to live without moving the map and ordinary taps open no point comparison');
      assert(mrmsRequests > 0, 'national mode requested the MRMS mosaic');
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  }
} finally {
  await browser.close();
}
