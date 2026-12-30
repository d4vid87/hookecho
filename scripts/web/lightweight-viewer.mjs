import assert from 'node:assert/strict';
import puppeteer from 'puppeteer';
import {fixtureHrrr, fixtureRadar} from './fixtures/radar.mjs';
import {installUiTargets, settledTarget, targetPoint} from './fixtures/ui.mjs';

const base = process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:8773/';
const archiveHash = 'goto=KTLX,-97.6,35.35,8,2013-05-20T20:38:33Z,bm:highway-spine';
const address = '175 E 2nd St, Suite 200, Tulsa, OK 74103-1234';
const match = {matchedAddress: '175 E 2ND ST, TULSA, OK, 74103', coordinates: {x: -95.9895, y: 36.1554}};
const misspelling = '175 E Brooke St Tulsa OK 74103';
const suggestion = {matchedAddress: '175 E BROOK ST, TULSA, OK, 74103', coordinates: {x: -95.9921, y: 36.1492}};
const warning = {
  type: 'Feature',
  geometry: {type: 'Polygon', coordinates: [[[-99, 35], [-91, 35], [-91, 42], [-99, 42], [-99, 35]]]},
  properties: {id: 'urn:fixture:lightweight-national', event: 'Tornado Warning', areaDesc: 'National map fixture',
    sent: new Date(Date.now() - 60000).toISOString(), expires: new Date(Date.now() + 1800000).toISOString(),
    status: 'Actual', urgency: 'Immediate', severity: 'Extreme', certainty: 'Observed'},
};
const json = value => ({status: 200, contentType: 'application/geo+json', body: JSON.stringify(value)});
const sites = {KINX: [-95.5647, 36.1750], KTLX: [-97.2778, 35.3331], KFWS: [-97.3031, 32.5731]};

// Analysis exposes the first map. In Inset, infer the top of the single map
// from the rendered height and bottom inset so the station ribbon is included.
// Use the rendered camera, since a warning or station handoff can move it before the next tap.
async function mapPoint(page, [lon, lat]) {
  return page.evaluate(([lon, lat]) => {
    const frames = globalThis.__hookechoMapTrace.frames;
    const [, , , zoom, centerX, centerY, width, height] = frames.findLast(frame => frame[1] === 0);
    const controls = globalThis.__hookechoUiTargets.controls;
    const canvas = document.getElementById('hookecho');
    const rect = canvas.getBoundingClientRect();
    const {scale: pixels} = controls['Edit top bar'][0];
    const {x: left, y: top} = controls['Analysis map 1']?.[0] ??
      {x: 8, y: canvas.height / pixels - height - 8};
    const worldHeight = 0.5 - Math.asinh(Math.tan(lat * Math.PI / 180)) / (2 * Math.PI);
    const scale = 256 * 2 ** zoom;
    const x = left + width / 2 + ((lon + 180) / 360 - centerX) * scale;
    const y = top + height / 2 + (worldHeight - centerY) * scale;
    return {x: rect.left + x * pixels * rect.width / canvas.width,
      y: rect.top + y * pixels * rect.height / canvas.height};
  }, [lon, lat]);
}

// Drive the lower-right pane so linking is tested from a follower as well as on first entry.
async function zoomAnalysis(page, phone, direction) {
  const {width, height} = page.viewport();
  const x = Math.round(width * 0.8), y = Math.round(height * 0.65);
  const initial = await page.evaluate(() => readTestScene().workspace.panes[3].zoom);
  if (phone) {
    // Use distinct touch handles so both fingers stay down across map repaints.
    const painted = async () => {
      const count = await page.evaluate(() => globalThis.__hookechoMapTrace.frames.length);
      await page.waitForFunction(n => globalThis.__hookechoMapTrace.frames.length > n,
        {timeout: 5000}, count);
    };
    const start = direction > 0 ? 15 : 36;
    const left = await page.touchscreen.touchStart(x - start, y);
    await painted();
    const right = await page.touchscreen.touchStart(x + start, y);
    try {
      await painted();
      for (let step = 1; step <= 3; step++) {
        const spread = start + direction * step * 7;
        await Promise.all([left.move(x - spread, y), right.move(x + spread, y)]);
        await painted();
      }
    } finally {
      await Promise.all([left.end(), right.end()]);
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
  for (const device of process.argv.length > 2 ? process.argv.slice(2) : ['desktop', 'phone']) {
    assert(['desktop', 'phone'].includes(device), 'Expected desktop or phone');
    const phone = device === 'phone';
    const context = await browser.createBrowserContext();
    try {
      const page = await context.newPage();
      await page.setViewport(phone ? {width: 393, height: 852, isMobile: true, hasTouch: true} : {width: 1280, height: 900});
      await page.setBypassServiceWorker(true);
      await installUiTargets(page);
      await page.evaluateOnNewDocument(phone => {
        Object.defineProperty(navigator, 'gpu', {value: undefined});
        localStorage.setItem('hookecho-settings', JSON.stringify({
          layout: 'Harbor', setup_done: true, seeded_workspaces: true, default_site: 'KTLX',
          radar_feed: 'ArchiveOnly', radar_workspace: true, ui_scale: 1, mute_alerts: true,
          markers: !phone && location.search === '?archive' ? [] : [{id: 'home', name: 'Home', lat: 35.47, lon: -97.51, home: true}],
        }));
        globalThis.__hookechoMapTraceEnabled = true;
        globalThis.readTestScene = () => location.hash.startsWith('#scene=')
          ? JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))) : null;
      }, phone);
      const errors = [];
      const radarRequests = [];
      const geocodes = [];
      let mrmsRequests = 0;
      let holdMosaic;
      const hrrrRequests = [];
      let hrrrAvailable = false;
      page.on('pageerror', error => errors.push(error.message));
      page.on('request', request => {
        const url = new URL(request.url());
        if (url.href.includes('nexrad-level2.s3.amazonaws.com') || url.href.includes('nexrad-level3.s3.amazonaws.com')) {
          radarRequests.push(decodeURIComponent(url.href));
        }
      });
      await fixtureRadar(page, {emptyOverlays: true, vector: true, loopFrames: true, outlooks: true, forecast: true,
        // The canned listing cannot decode a current Level III scan. Hold it while the
        // test confirms the site handoff, before the feed recovery can pick a nearby site.
        networkState: {delayLevel3BaseListingMs: 2500},
        vectorResponse: async () => ({
          status: 200, contentType: 'application/json',
          body: JSON.stringify({tiles: [base + 'vector-fixture/{z}/{x}/{y}.pbf']}),
        }),
        alertsResponse: () => json({type: 'FeatureCollection', features: [warning]}),
        warningArchiveResponse: () => json({type: 'FeatureCollection', features: []}),
        geocodeResponse: url => {
          // Intercept both services so a routing regression never sends the address off-device.
          const census = url.href.includes('geocoding.geo.census.gov/geocoder/locations/onelineaddress');
          const query = census ? url.searchParams.get('address') : 'unexpected geocoder';
          geocodes.push(query);
          const addressMatches = [query === misspelling ? suggestion : match];
          return {...json(census ? {result: {addressMatches}} : []),
            contentType: 'application/json', headers: {'Access-Control-Allow-Origin': '*', 'Cache-Control': 'no-store'}};
        },
        // Start offline to exercise retry, then serve a distinct GRIB2 per forecast lead.
        hrrrResponse: url => {
          hrrrRequests.push(url.pathname);
          return hrrrAvailable ? fixtureHrrr(url) : {status: 404, body: 'No run available'};
        },
        mrmsResponse: async () => {
          mrmsRequests++;
          if (holdMosaic) await holdMosaic;
          return {status: 200, contentType: 'application/xml', body: '<ListBucketResult/>'};
        },
      });
      const afterPaint = () => page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const tap = async (x, y) => {
        await (phone ? page.touchscreen.tap(x, y) : page.mouse.click(x, y));
        await afterPaint();
      };
      const dragMap = async (x, y) => {
        if (phone) {
          await page.touchscreen.touchStart(x, y);
        } else {
          await page.mouse.move(x, y);
          await afterPaint();
          await page.mouse.down();
        }
        await afterPaint();
        for (const offset of [16, 32, 48]) {
          await (phone ? page.touchscreen.touchMove(x + offset, y) : page.mouse.move(x + offset, y));
          await afterPaint();
        }
        // Hold before release so pan inertia cannot move the camera during the next assertion.
        await new Promise(resolve => setTimeout(resolve, 120));
        await (phone ? page.touchscreen.touchEnd() : page.mouse.up());
      };
      const click = async name => {
        if (!phone && ['Places', 'Map controls', 'Map & colors', 'MRMS mosaic', 'SPC Outlook'].includes(name)
            && !await page.evaluate(name => !!globalThis.__hookechoUiTargets.controls[name], name)) {
          await click('Tools');
        }
        const point = await settledTarget(page, name);
        if (name === '3D map' || name === '3D view')
          assert.equal(await page.evaluate(({x, y}) => document.elementFromPoint(x, y)?.id, point),
            'hookecho', name + ' must receive the tap');
        await tap(point.x, point.y);
      };
      const where = async (fn, ...args) => page.waitForFunction(fn, {timeout: 30000}, ...args);
      const checkCatalog = async () => {
        await click('Browse');
        await click('Favorite Storms in view');
        await click('Favorites');
        await targetPoint(page, 'Storms in view');
        await click('Favorite Storms in view');
        await click('Active');
        await click('Done');
        await targetPoint(page, 'Browse');
        console.log('Layer catalog opens, stars and removes a favorite, filters and closes');
      };
      const displayChoice = async (picker, option) => {
        const label = `${picker}: ${option}`;
        await click(picker);
        await targetPoint(page, label);
        await click(label);
        // Choices stay visible so people can compare styles without reopening a menu.
        await targetPoint(page, label);
      };
      const views = ['Local radar', 'National Overview', 'Quad Pane'];
      const checkRadarToolbar = async ({archive = false, day = false} = {}) => {
        await targetPoint(page, 'Edit top bar');
        await afterPaint();
        const targets = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
        const {width, height} = page.viewport();
        const rows = [
          ['Local radar', 'National Overview', 'Dual Pane', 'Quad Pane',
            'Locate with GPS', targets['Go live'] ? 'Go live' : 'Live mode', 'Archive scans',
            'Hide shortcuts'],
          ['Layers', 'MRMS mosaic', 'SPC Outlook', 'Places', 'Map & colors',
            'Forecast tools', 'Map controls', 'Quick map tools', ...(day ? ['Tools'] : ['Toggle Field mode', 'Broadcast']), 'Edit top bar'],
        ];
        for (const [index, row] of rows.entries()) {
          let right = 0;
          for (const name of row) {
            assert.equal(targets[name]?.length, 1, 'one visible ' + name);
            const [{x, y, w, h}] = targets[name];
            assert(w >= 44 && h >= (index ? 56 : 44) && x >= right - 0.01 && x + w <= width &&
              y >= (index ? 58 : 0) && y+h <= (index ? 118 : 58),
              name + ' must fit in its Clearline row without overlapping its neighbor');
            right = x+w;
          }
        }
        const player = [targets['Pause radar loop'] ? 'Pause radar loop' : 'Play radar loop', 'Station previous scan', 'Station next scan', 'Restart radar loop'];
        if (archive) assert.ok(targets['Go live'], 'Live is available in the header during replay');
        for (const name of player) assert(targets[name][0].y > height-90, name + ' stays with playback');
        if (day) {
          await click('Tools');
          await targetPoint(page, 'SPC outlook Day 3');
          await targetPoint(page, 'Toggle Field mode');
          await targetPoint(page, 'Broadcast');
          await click('Tools');
          await where(() => !globalThis.__hookechoUiTargets.controls['SPC outlook Day 3']);
        }
      };
      const drawer = async open => {
        await click('Map controls');
        await where(open => Boolean(globalThis.__hookechoUiTargets.controls['Close controls']) === open, open);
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
        // Keep a fresh trace across mode changes so pane 0 does not use an earlier layout.
        await page.evaluate(() => { globalThis.__hookechoMapTrace.frames.length = 0; });
        await click(name);
        await where(() => !globalThis.__hookechoUiTargets.controls['Close controls']);
        for (const view of views) await targetPoint(page, view);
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
      // Start with a direct archive link and no saved location. A hash change alone bypasses startup.
      const archiveUrl = new URL(base);
      archiveUrl.search = '?archive';
      archiveUrl.hash = archiveHash;
      await page.goto(archiveUrl.href, {waitUntil: 'domcontentloaded'});
      await targetPoint(page, phone ? 'Time details' : 'Go live');
      await targetPoint(page, 'Play radar loop');
      await where(() => readTestScene()?.time_mode === 'exact' && readTestScene()?.workspace.panes[0].site === 'KTLX'
        && readTestScene()?.radar_sources?.[0]?.object);
      assert.equal(await page.evaluate(() => readTestScene().workspace.panes[0].basemap), 'highway-spine',
        'an explicit archive basemap takes precedence over the default');
      await where(() => ['map', 'weather'].every(name =>
        performance.getEntriesByName(`hookecho-first-${name}-draw`, 'mark').length === 1));
      const savedSetting = (key, value) => where((key, value) =>
        JSON.parse(localStorage.getItem('hookecho-settings'))?.[key] === value, key, value);
      const mapPosition = () => page.evaluate(() => {
        const pane = readTestScene().workspace.panes[0];
        return [pane.site, pane.lon, pane.lat, pane.zoom];
      });
      const searchAddress = async (mode, query = address) => {
        const near = query === misspelling;
        const {matchedAddress, coordinates} = near ? suggestion : match;
        const before = await mapPosition();
        const requests = geocodes.length;
        await page.evaluate(() => { globalThis.__hookechoMapTrace.frames.length = 0; });
        if (phone) await click('More tools');
        const places = await targetPoint(page, 'Places');
        if (!phone) assert(places.y < page.viewport().height / 2, 'Places is on the top bar');
        assert(!await page.evaluate(() => Boolean(globalThis.__hookechoUiTargets.controls['Search locations'])),
          'the scan card does not duplicate location search');
        await click('Places');
        await click('Business, U.S. address, city or ZIP code');
        await page.keyboard.type(query, {delay: 15});
        await afterPaint();
        if (phone) await click('Find place');
        else await page.keyboard.press('Enter');
        const result = `${matchedAddress} (approximate)`;
        await targetPoint(page, result);
        await afterPaint();
        const controls = await page.evaluate(() => Object.keys(globalThis.__hookechoUiTargets.controls));
        assert.equal(controls.includes('Did you mean?'), near, 'only a spelling suggestion needs confirmation');
        if (near) {
          assert(!controls.includes(`Save ${result}`), 'an unconfirmed suggestion cannot be bookmarked');
        } else {
          const save = await targetPoint(page, `Save ${result}`);
          const locate = await targetPoint(page, 'Use my location');
          assert(save.x < page.viewport().width - 20 && locate.y > save.y,
            'the result, its bookmark and device location all fit after the dialog grows');
        }
        assert.deepEqual(geocodes.slice(requests), [near ? misspelling : '175 E 2nd St Tulsa OK 74103'],
          'Census receives one address without the unit or ZIP extension');
        assert.deepEqual(await mapPosition(), before, 'search results leave the radar view unchanged until selection');
        assert(await page.evaluate(() => {
          const frames = globalThis.__hookechoMapTrace.frames.filter(frame => frame[1] === 0);
          return frames.length > 0 && frames.every(frame => frame[3] === frames[0][3]
            && frame[4] === frames[0][4] && frame[5] === frames[0][5]);
        }), 'opening search, typing and receiving matches do not move the rendered camera');
        await click(result);
        await where((mode, site, {x, y}) => {
          const scene = readTestScene();
          const pane = scene?.workspace.panes[0];
          return !globalThis.__hookechoUiTargets.controls['Done'] && scene?.time_mode === mode
            && pane.show_radar && pane.site === site && pane.zoom === 12
            && Math.abs(pane.lon - x) < 0.0001 && Math.abs(pane.lat - y) < 0.0001;
        }, mode, mode === 'live' ? 'KINX' : before[0], coordinates);
        if (mode === 'live') {
          await afterPaint();
          const [, lon, lat, zoom] = await mapPosition();
          assert(Math.abs(lon - coordinates.x) < 0.0001 && Math.abs(lat - coordinates.y) < 0.0001
            && zoom === 12, 'the local warning check preserves the selected address view');
        }
      };
      const checkGateFilter = async mode => {
        if (phone) await click('More tools');
        await click('Map & colors');
        await click('Rain intensity palette');
        const targets = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
        const back = targets['Back to map controls'][0], done = targets['Close controls'][0];
        const first = targets['Basemap'][0], last = targets['Alert polygons'][0];
        const rail = targets['Gate filter'][0];
        assert(back.w >= 44 && back.h >= 44 && back.h === done.h && back.y === done.y,
          'color navigation buttons share a full-height row');
        assert(Math.abs(back.x - first.x) <= 1 && Math.abs(done.x + done.w - last.x - last.w) <= 1,
          'the first and last color tabs line up with the header');
        assert(Math.abs(rail.x - back.x) <= 1 && Math.abs(rail.x + rail.w - done.x - done.w) <= 1,
          'gate filter uses the full panel width');
        const expectFilter = expected => where((mode, expected) => {
          const scene = readTestScene();
          const pane = scene?.workspace.panes[0];
          const cutoff = pane?.thresholds.find(([product]) => product === 'Reflectivity')?.[1] ?? null;
          const saved = JSON.parse(localStorage.getItem('hookecho-settings')).gate_filter_dbz;
          return scene?.time_mode === mode && pane.moment === 'Reflectivity' && saved === cutoff
            && (expected === 'raised' ? cutoff > 16 : cutoff === expected);
        }, mode, expected);
        await click('Gate filter'); // Midpoint of the slider, above the 16 dBZ default.
        await expectFilter('raised');
        await click('Turn off gate filter');
        await expectFilter(null);
        await click('Reset gate filter');
        await expectFilter(16);
        if (mode === 'exact') {
          await click('Display range');
          await click('Up to 230 km');
          await savedSetting('full_coverage_radar', false);
          await click('Full available');
          await savedSetting('full_coverage_radar', true);
          await click('Display range');
        }
        await click('Close controls');
        await where(() => !globalThis.__hookechoUiTargets.controls['Basemap']);
        console.log(`${mode} station gate filter updates, switches off and resets to 16 dBZ`);
      };
      const flatPosition = await mapPosition();
      const archivedScan = await page.evaluate(() => readTestScene().radar_sources[0].object);
      // The default viewer opens the archive volume over the old camera dock.
      // This fixture has only one sweep, so verify the handoff and return path.
      const returnFromVolume = async () => {
        const frame = await page.waitForSelector('#storm-volume iframe');
        assert.equal(await frame.evaluate(el => el.liveVolume.archive), archivedScan);
        const viewer = await frame.contentFrame();
        await viewer.waitForSelector('body.live #back', {visible: true});
        // Check the shipped document, even with no multi-tilt data on this fixture.
        const defaults = await viewer.evaluate(() => ({
          layers: Array.from(document.querySelectorAll('#groundLayers input:checked'), el => el.id),
          products: Array.from(document.querySelectorAll('#products #product option'), el => el.value),
          modes: Array.from(document.querySelectorAll('#volumeApp [data-view]'), el => el.dataset.view),
          stage: !!document.querySelector('#volumeWorkspace .flexlayout__layout [data-window="stage"] #scene'),
          trends: !!document.querySelector('#trendOpen') && !!document.querySelector('#loadMetrics'),
          altitude: !!document.querySelector('#heightMode') && !!document.querySelector('#levelPicker #level'),
        }));
        assert.deepEqual(defaults.layers.sort(), ['radarSite', 'roads', 'towns', 'tracks', 'warnings']);
        assert.deepEqual(defaults.modes, ['3d', 'top', 'slice']);
        assert(defaults.stage, 'Expected the radar canvas in the Storm volume workspace');
        for (const key of ['ref', 'vel', 'cc', 'sw', 'srv', 'rot', 'zdr', 'kdp'])
          assert(defaults.products.includes(key), 'Missing 3D product ' + key);
        assert(defaults.trends && defaults.altitude, 'Missing 3D analysis controls');
        if (phone) await viewer.tap('#back');
        else await viewer.click('#back');
        await page.waitForSelector('#storm-volume', {hidden: true});
        await afterPaint();
        assert.equal(await page.evaluate(() => readTestScene().radar_sources[0].object), archivedScan);
      };
      if (phone) {
        // A phone has its own controls. Exercise real touch input on the dock,
        // sheets, and maps without assuming that the desktop toolbar exists.
        const controls = () => page.evaluate(() => globalThis.__hookechoUiTargets.controls);
        const closed = name => where(name => !globalThis.__hookechoUiTargets.controls[name], name);
        const more = async name => {
          await click('More tools');
          await click(name);
        };
        const checkTargets = async names => {
          await Promise.all(names.map(name => targetPoint(page, name)));
          const current = await controls();
          const {width, height} = page.viewport();
          const occupied = [];
          for (const name of names) {
            const [{x, y, w, h}] = current[name];
            assert(w >= 44 && h >= 44, `${name} needs a touch target of at least 44 × 44`);
            assert(x >= 0 && y >= 0 && x + w <= width && y + h <= height, `${name} fits the phone`);
            for (const prior of occupied) {
              assert(prior.x + prior.w <= x || x + w <= prior.x || prior.y + prior.h <= y || y + h <= prior.y,
                `${name} overlaps ${prior.name}`);
            }
            occupied.push({name, x, y, w, h});
          }
        };
        const primary = ['Switch interface', 'Station', 'Open weather alerts', 'GPS', '3D view',
          'Choose radar product', 'Time details', 'Play radar loop', 'Scrub radar scans',
          'Layers', 'Models', 'Compare', 'More tools'];
        await checkTargets(primary);
        assert(!(await controls())['Quick map tools'], 'Midnight replaces the desktop toolbar on phones');
        await click('Time details');
        await targetPoint(page, 'Archive go live');
        await click('Close sheet');
        await closed('Close sheet');
        await click('Station');
        await click('Choose radar station');
        await targetPoint(page, 'Radar site search');
        assert(!(await controls())['Station'], 'the station picker hides floating buttons');
        await click('Close');
        await closed('Radar site search');
        await afterPaint();
        if ((await controls())['Close sheet']) {
          await click('Close sheet');
          await closed('Close sheet');
        }
        for (const [title, product] of [['Velocity', 'Velocity'], ['Rain intensity (reflectivity)', 'Reflectivity']]) {
          await click('Choose radar product');
          await click(title);
          await where(product => readTestScene().workspace.panes[0].moment === product, product);
        }
        await checkGateFilter('exact');
        await more('Source & tilt');
        await targetPoint(page, 'Close controls');
        assert(Object.keys(await controls()).some(label => label.startsWith('Select elevation ')));
        await click('Close controls');
        await click('3D view');
        await returnFromVolume();
        await where(() => readTestScene().workspace.panes[0].pitch_deg === 45);
        await checkTargets(['GPS', '2D map', 'Storm profile', 'Expand 3D controls']);
        await click('Storm profile');
        await targetPoint(page, 'Storm profile at map center');
        await click('Back to 3D controls');
        await click('2D map');
        await where(() => readTestScene().workspace.panes[0].pitch_deg === 0);
        await click('Layers');
        await checkCatalog();
        for (const layer of ['Storm tracks', 'Surface obs', 'Satellite', 'Tropical']) {
          await targetPoint(page, 'Toggle ' + layer);
        }
        await click('Satellite');
        await click('Water vapor');
        await click('Infrared');
        await click('Close Layers');
        await checkTargets(primary);
        assert.deepEqual(await mapPosition(), flatPosition, 'Midnight preserves the archive camera');
        assert.equal(await page.evaluate(() => readTestScene().radar_sources[0].object), archivedScan);
        console.log('Midnight touch targets, product picker, gate filter, 3D profile and layers keep the archive intact');

        await click('Switch interface');
        await click('Tandem');
        const expectCompare = count => where(count => {
          const scene = readTestScene(), view = scene?.workspace;
          const products = ['Reflectivity', 'Velocity', 'CorrelationCoefficient', 'DifferentialReflectivity'];
          return view?.panes.length === count && view.link_cameras && view.link_times
            && scene.lock_source_frame && view.chrome?.analyst_open && scene.time_mode === 'exact'
            && view.panes.every((pane, i) => pane.moment === products[i] && pane.site === 'KTLX'
              && pane.show_radar && pane.show_legend && !pane.srv
              && globalThis.__hookechoUiTargets.controls[`Analysis map ${i + 1}`]);
        }, count);
        await expectCompare(2);
        await savedSetting('phone_layout', 'Tandem');
        const headers = n => Array.from({length: n}, (_, i) =>
          [`Change product in pane ${i + 1}`, `Expand pane ${i + 1}`]).flat();
        await checkTargets(['Switch interface', 'Station', 'Open weather alerts', 'Choose panes',
          'Swap panes', 'Center', 'Layers', '3D view', 'More tools', ...headers(2)]);
        const first = await targetPoint(page, 'Analysis map 1');
        const second = await targetPoint(page, 'Analysis map 2');
        assert(first.y < second.y && first.x === second.x, 'Portrait comparisons stack vertically');
        await click('Swap panes');
        assert.deepEqual(await targetPoint(page, 'Analysis map 1'), second);
        assert.deepEqual(await targetPoint(page, 'Analysis map 2'), first);
        await click('Swap panes');
        await click('Expand pane 2');
        await targetPoint(page, 'Restore analysis grid');
        await closed('Swap panes');
        await click('Restore analysis grid');
        await click('Choose panes');
        await click('Four panes');
        await expectCompare(4);
        await checkTargets(headers(4));
        await closed('Swap panes');
        for (const [code, moment] of [['REF', 'Reflectivity'], ['CC', 'CorrelationCoefficient']]) {
          await click('Change product in pane 3');
          await click(`Use ${code} in this pane`);
          await where(moment => readTestScene().workspace.panes[2].moment === moment, moment);
        }
        await expectCompare(4);
        await zoomAnalysis(page, true, 1);
        await zoomAnalysis(page, true, -1);
        const spot = await targetPoint(page, 'Analysis map 3');
        await dragMap(spot.x, spot.y);
        await where(lon => {
          const {active, panes} = readTestScene().workspace;
          return active === 2 && Math.abs(panes[2].lon - lon) > 0.001
            && panes.every(p => p.lon === panes[2].lon && p.lat === panes[2].lat && p.zoom === panes[2].zoom);
        }, flatPosition[1]);
        await tap(spot.x, spot.y);
        await click('Clear pinned readings');
        await click('Play radar loop');
        await targetPoint(page, 'Pause radar loop');
        await click('Scrub radar scans');
        await targetPoint(page, 'Play radar loop');
        await where(() => {
          const sources = readTestScene()?.radar_sources;
          // The fixture includes REF, CC and ZDR but has no velocity sweep.
          return sources?.[0]?.object && [2, 3].every(i => sources[i]?.object === sources[0].object);
        });
        await click('Switch interface');
        await click('Midnight');
        await where(() => readTestScene().workspace.panes.length === 1
          && readTestScene().workspace.panes[0].moment === 'CorrelationCoefficient');
        await savedSetting('phone_layout', 'Midnight');
        await checkTargets(primary);
        console.log('Tandem preserves the chosen product across swapping, focus, quad, pinch, scrub and return to Midnight');

        await more('Map & colors');
        await click('Specific differential phase palette');
        await targetPoint(page, 'Search radar palettes');
        await click('Specific differential phase palette: CMRmap');
        await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).palettes.KDP === 'builtin:CMRmap');
        assert.equal(await page.evaluate(() => readTestScene().workspace.panes[0].moment), 'CorrelationCoefficient');
        await click('Specific differential phase palette: Default');
        await where(() => !JSON.parse(localStorage.getItem('hookecho-settings')).palettes.KDP);
        console.log('Phone WxTools selection and reset preserve the active product');
        await click('Basemap');
        await click('Basemap: Copper');
        await where(() => readTestScene().workspace.panes[0].basemap === 'copper');
        await click('Close controls');
        await closed('Close controls');
        await searchAddress('exact', misspelling);
        await searchAddress('exact');
        await click('Time details');
        await click('Archive go live');
        await where(() => readTestScene()?.time_mode === 'live');
        await click('Open weather alerts');
        await targetPoint(page, 'Read Tornado Warning');
        assert(!(await controls())['More tools'], 'the alerts panel hides the dock');
        await click('Watch');
        await closed('Read Tornado Warning');
        await click('Clear filters');
        await click('Read Tornado Warning');
        await targetPoint(page, 'Show on map');
        assert(!(await controls())['Open full bulletin'], 'only the full warning panel opens');
        await click('Close alert panel');
        await closed('Close alert panel');
        await more('Places');
        await click('Home radius 10 mi');
        await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).markers[0].alert_radius_mi === 10);
        await click('Done');
        await more('Controls');
        for (const tool of ['Studio', 'Field mode']) {
          await click(tool);
          if (tool === 'Field mode') {
            await checkTargets(['Field Target', 'Field Watch', 'Field Route', 'Field Log', 'Field Offline']);
            await click('Field Log');
            await click('Log Rain');
            await click('Undo observation');
            await closed('Undo observation');
            await click('Field Target');
            await targetPoint(page, 'Pick target');
          }
          await click('Back to map controls');
        }
        console.log('Midnight opens Studio and Field mode from Controls');
        await click('Decrease Frames');
        await savedSetting('live_loop_frames', 5);
        await click('Increase Frames');
        await savedSetting('live_loop_frames', 6);
        await click('Close controls');
        assert(!await page.evaluate(() => readTestScene().workspace.panes[0].fields_on.includes('mrms.composite-reflectivity')));
        await more('MRMS');
        await where(() => readTestScene().workspace.panes[0].fields_on.includes('mrms.composite-reflectivity'));
        await more('MRMS');
        await where(() => !readTestScene().workspace.panes[0].fields_on.includes('mrms.composite-reflectivity'));
        await more('SPC outlook');
        await click('Day 2');
        await where(() => readTestScene().filters.outlook_day === 2);
        await more('National');
        await waitForNationalCamera();
        await where(() => readTestScene().workspace.panes[0].fields_on.includes('mrms.composite-reflectivity'));
        await click('Weather legend');
        await click('Close weather legend');
        await click('HRRR forecast');
        await targetPoint(page, 'Retry national data');
        hrrrAvailable = true;
        await click('Play HRRR loop');
        await targetPoint(page, 'Pause HRRR loop');
        await where(() => readTestScene().products.hrrr_fcst_hour === 6);
        await click('Pause HRRR loop');
        await click('Live radar');
        await click('Local radar');
        await targetPoint(page, 'Choose radar product');
        await where(() => readTestScene().workspace.panes[0].show_radar);
        assert.deepEqual(errors, []);
        console.log('Phone address search, alerts, Places, playback settings, MRMS, SPC and national forecast loop');
        continue;
      }
      await checkGateFilter('exact');
      assert.deepEqual(await mapPosition(), flatPosition, 'filtering keeps the paused map in place');
      assert.equal(await page.evaluate(() => readTestScene().radar_sources[0].object), archivedScan);
      await targetPoint(page, 'Play radar loop');
      await click('Radar detail');
      const angles = await page.evaluate(() => Object.keys(globalThis.__hookechoUiTargets.controls)
        .filter(label => label.startsWith('Select elevation ')));
      assert(angles.length > 0, 'the archived scan exposes its elevations from the station card');
      await click(angles[0]);
      await click('Close controls');
      const projection = async (pitch, singleArchive = false) => {
        await click(pitch ? '3D map' : '2D map');
        if (pitch && singleArchive) await returnFromVolume();
        await where(pitch => readTestScene()?.workspace.panes.every(pane =>
          pane.pitch_deg === pitch && pane.bearing_deg === 0 && !pane.globe), pitch);
      };
      const [flat, tilted] = await Promise.all(['2D map', '3D map', 'Open weather alerts']
        .map(name => targetPoint(page, name)));
      assert(flat.x < tilted.x && flat.y === tilted.y);
      assert(flat.x > page.viewport().width * 0.85 && flat.y < 200, 'view switch at upper right');
      assert.equal(await page.evaluate(() => readTestScene().workspace.panes[0].pitch_deg), 0,
        'a map without a saved orientation starts in 2D');
      for (const pitch of [45, 0]) {
        await projection(pitch, true);
        if (pitch) {
          // Flat is omitted from shared scenes. Explicit peak heights persist.
          const control = key => (readTestScene()?.workspace.panes[0].appearance.radar_relief ?? 0) === key;
          await targetPoint(page, 'Storm profile');
          assert(await page.evaluate(() => {
            const controls = globalThis.__hookechoUiTargets.controls;
            return !controls['Live storm volume'] && !controls['Map tilt'];
          }), 'archived 3D opens on the dock without live data or expanded sliders');
          await click('Expand 3D controls');
          await targetPoint(page, 'Flat rain');
          assert(await page.evaluate(control, 0), 'Tilt opens with flat rain');
          await click('Normal rain peaks');
          await where(control, 1);
          await click('High rain peaks');
          await where(control, 2);
          await projection(0);
          await projection(45, true);
          assert(await page.evaluate(control, 2), 'returning to 3D keeps the chosen peak height');
          await click('Storm profile');
          await targetPoint(page, 'Storm profile at map center');
          await click('Back to 3D controls');
          assert(await page.evaluate(control, 2), 'profiling preserves peak height');
          await click('Expand 3D controls');
          await click('Flat rain');
          await where(control, 0);
          await click('Bearing');
          await where(() => readTestScene()?.workspace.panes[0].bearing_deg > 90);
          await click('Collapse 3D controls');
          await click('Expand 3D controls');
          await click('Face north');
          await where(() => readTestScene()?.workspace.panes[0].bearing_deg === 0);
          await click('Map tilt');
          await where(() => readTestScene()?.workspace.panes[0].pitch_deg < 40);
          await click('Reset 3D view');
          await where(() => {
            const pane = readTestScene()?.workspace.panes[0];
            return pane?.pitch_deg === 45 && pane.bearing_deg === 0 && (pane.appearance.radar_relief ?? 0) === 0;
          });
        } else {
          await where(() => !globalThis.__hookechoUiTargets.controls['Face north']);
        }
        assert.deepEqual(await mapPosition(), flatPosition, 'map projection keeps station, location and scale');
        assert.equal(await page.evaluate(() => readTestScene().radar_sources[0].object), archivedScan);
        await targetPoint(page, 'Play radar loop');
      }
      console.log('3D and north-up 2D preserve the paused scan, station and camera position');
      await checkRadarToolbar({archive: true});
      await click('Layers');
      await checkCatalog();
      for (const layer of ['Storm tracks', 'Surface obs', 'Satellite', 'Tropical']) {
        await targetPoint(page, 'Toggle ' + layer);
        await click(layer);
        if (layer === 'Surface obs') {
          await click('Station plots');
          await click('Simple');
        } else if (layer === 'Satellite') {
          await click('Water vapor');
          await click('Infrared');
        } else if (layer === 'Tropical') {
          assert.equal(await page.evaluate(() => Boolean(globalThis.__hookechoUiTargets.controls['Refresh tropical data'])),
            false, 'Live tropical guidance stays paused in an archive');
        }
        await click('Toggle ' + layer);
      }
      await click('Close Layers');
      await where(() => !globalThis.__hookechoUiTargets.controls['Close Layers']);
      assert.deepEqual(await mapPosition(), flatPosition, 'layers keep the site and camera');
      assert.equal(await page.evaluate(() => readTestScene().radar_sources[0].object), archivedScan);
      await checkRadarToolbar({archive: true});
      await click('Choose radar product');
      await click('Show velocity');
      await where(() => readTestScene()?.workspace.panes[0].moment === 'Velocity');
      await click('Choose radar product');
      await click('Show rain intensity');
      await where(() => readTestScene()?.workspace.panes[0].moment === 'Reflectivity');
      await searchAddress('exact', misspelling);
      await searchAddress('exact');
      assert.equal(await page.evaluate(() => readTestScene().radar_sources[0].object), archivedScan);
      await targetPoint(page, 'Play radar loop');
      await click('Choose radar station');
      await targetPoint(page, 'Radar site search');
      await afterPaint();
      // The live link below reuses this profile. An open station picker is
      // restored on reload and intentionally hides Quick map tools.
      await click('Close');
      await where(() => !globalThis.__hookechoUiTargets.controls['Radar site search']
        && JSON.parse(localStorage.getItem('hookecho.recovery.v1'))?.session.workspace.chrome.drawer === null);
      console.log('direct archive links stay paused and product, location and station shortcuts work');

      const url = new URL(base);
      url.hash = 'goto=KTLX,-97.51,35.47,8';
      await page.goto(url.href, {waitUntil: 'domcontentloaded'});
      await targetPoint(page, 'Open weather alerts');
      await targetPoint(page, 'Choose radar product');
      await targetPoint(page, 'Radar detail');
      await click('Tornado Warning · Home is inside');
      await targetPoint(page, 'All alerts');
      await targetPoint(page, 'Show on map');
      await click('Close alert panel');
      await where(() => !globalThis.__hookechoUiTargets.controls['Close alert panel']);
      await checkRadarToolbar();
      assert.equal(await page.evaluate(() => Boolean(globalThis.__hookechoUiTargets.controls['Close controls'])), false);
      await click('Open weather alerts');
      await targetPoint(page, 'Close alert panel');
      const readWarning = 'Read Tornado Warning';
      await targetPoint(page, readWarning);
      await targetPoint(page, 'Show Tornado Warning on map');
      await click('Watch');
      await targetPoint(page, 'Clear filters');
      assert(!await page.evaluate(name => Boolean(globalThis.__hookechoUiTargets.controls[name]), readWarning),
        'the watch filter excludes a tornado warning');
      await click('Clear filters');
      await targetPoint(page, readWarning);
      await click('Search alerts');
      await click('Filter alerts');
      await page.keyboard.type('fixture', {delay: 15});
      await afterPaint();
      await targetPoint(page, readWarning);
      await page.keyboard.type('zzz', {delay: 15});
      await click('Clear filters');
      await click(readWarning);
      await targetPoint(page, 'Show on map');
      await click('All alerts');
      await click('One-hour warning activity');
      await targetPoint(page, 'Back to alert list');
      await click('Close alert panel');
      await where(() => !globalThis.__hookechoUiTargets.controls['Close alert panel']);
      await click('Open weather alerts');
      await targetPoint(page, readWarning);
      await click('Close alert panel');
      await where(() => !globalThis.__hookechoUiTargets.controls['Close alert panel']);
      console.log('active warnings are searchable by area and reopen ahead of warning history');
      const assertNoAlertPreview = async () => {
        await afterPaint();
        assert.equal(await page.evaluate(() => Boolean(globalThis.__hookechoUiTargets.controls['Open full bulletin'])),
          false, 'the map never shows a secondary bulletin popup');
      };
      await assertNoAlertPreview();
      await tapMap([-97.05, 35.75]);
      await targetPoint(page, 'All alerts');
      await targetPoint(page, 'Show on map');
      await assertNoAlertPreview();
      await page.keyboard.press('Escape');
      await where(() => !globalThis.__hookechoUiTargets.controls['Close alert panel']);
      await assertNoAlertPreview();
      console.log('warning polygon opens only the full bulletin and closes cleanly');
      await drawer(true);
      await afterPaint();
      const quickActions = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
      for (const name of ['Settings', 'Layout & theme', 'Map & colors']) {
        assert(quickActions[name]?.[0].h >= 44, `${name} stays fully tappable with an active warning`);
      }
      for (const label of ['Choose radar station', 'Places', 'Open weather alerts']) {
        await targetPoint(page, label);
      }
      assert.equal(await page.evaluate(() => Boolean(globalThis.__hookechoUiTargets.controls['Saved locations'])), false,
        'saved places are managed in Find a location');
      const withoutAdvancedSettings = () => page.evaluate(() => {
        const controls = globalThis.__hookechoUiTargets.controls;
        return ['Automatic radar source', 'Hold newest scan', 'Basemap', 'Mute warning tone', 'Warning tracks off']
          .every(name => !controls[name]);
      });
      assert(await withoutAdvancedSettings(), 'advanced settings stay separate from quick actions');
      for (const label of ['Frame count', 'Playback speed']) await targetPoint(page, label);
      const playing = await page.evaluate(() => !!globalThis.__hookechoUiTargets.controls['Pause radar loop']);
      for (const pause of [playing, !playing]) {
        await click(pause ? 'Station pause' : 'Station play');
        await targetPoint(page, pause ? 'Play radar loop' : 'Pause radar loop');
        await targetPoint(page, 'Close controls');
      }
      await click('Increase Speed');
      await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).source_animation_speeds.radar === 10.5);
      const defaults = await page.evaluate(() => {
        const {site_marker, place_style, warning_track_minutes, live_loop_minutes, live_loop_frames, playback_hold_ms} =
          JSON.parse(localStorage.getItem('hookecho-settings'));
        return {site_marker, place_style, warning_track_minutes, live_loop_minutes, live_loop_frames, playback_hold_ms};
      });
      assert.deepEqual(defaults, {site_marker: 'sweep', place_style: 'tile', warning_track_minutes: 45,
        live_loop_minutes: null, live_loop_frames: 6, playback_hold_ms: 2000},
      'older settings pick up Sweep, Tile, 45-minute time marks and a six-frame loop with a two-second hold');
      await click('Decrease Speed');
      await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).source_animation_speeds.radar === 10);
      for (const [button, frames] of [['Decrease Frames', 5], ['Increase Frames', 6]]) {
        await click(button);
        await where(frames => {
          const value = JSON.parse(localStorage.getItem('hookecho-settings'));
          return value.live_loop_frames === frames && value.live_loop_minutes === null
            && value.source_animation_speeds.radar === 10;
        }, frames);
      }
      console.log('Controls adjusts frame count and FPS independently and saves each change');
      await drawer(false);
      const filter = await targetPoint(page, 'Adjust station gate filter');
      const detail = await targetPoint(page, 'Radar detail');
      assert(detail.y === filter.y && detail.x < filter.x, 'Source precedes the filter in the same row');
      // Use the recorded Level II scans while pinning the map. The stale Level III
      // fixture can trigger a station change between reading and saving the center.
      const selectSource = async (button, level) => {
        await click(button);
        await where(level => JSON.parse(localStorage.getItem('hookecho-settings')).radar_data_level === level, level);
      };
      await click('Radar detail');
      await selectSource('Use Level II radar', 'LevelII');
      await click('Close controls');
      await click('Places');
      await targetPoint(page, 'Home radius');
      await click('Home radius 10 mi');
      await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).markers[0].alert_radius_mi === 10);
      await click('Place map style');
      for (const style of ['Halo', 'Pin', 'Tile', 'Minimal', 'Classic']) {
        await click(`Place style: ${style}`);
        await where(style => JSON.parse(localStorage.getItem('hookecho-settings')).place_style === style, style.toLowerCase());
      }
      await click('Back to locations');
      await click('Pin map center');
      await click('Set as Home');
      await click('Home radius 50 mi');
      await click('Back to locations');
      await click('Edit Home');
      await targetPoint(page, 'Place name');
      await click('Home radius 5 mi');
      await click('Back to locations');
      const stored = await page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).markers);
      assert.equal(stored.length, 1, 'cancelled pin is not saved');
      assert.equal(stored[0].alert_radius_mi, 10, 'previewing styles and discarding edits preserves saved radius');
      await click('Home radius 20 mi');
      await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).markers[0].alert_radius_mi === 20);
      await targetPoint(page, 'View radar at Home');
      const pin = await mapPosition();
      await click('Pin map center');
      await click('Work');
      await click('Watch radius 5 mi');
      await click('Save place');
      await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).markers.length === 2);
      const work = await page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).markers[1]);
      assert.equal(work.icon, 'builtin:work');
      assert.equal(work.alert_radius_mi, 5);
      assert(Math.abs(work.lon - pin[1]) < 0.0001 && Math.abs(work.lat - pin[2]) < 0.0001);
      assert.deepEqual(await mapPosition(), pin, 'pinning the map center keeps the current view');
      await click('Places');
      await click('Edit Work');
      assert(!await page.evaluate(() => Boolean(globalThis.__hookechoUiTargets.controls['Close controls'])),
        'a tap inside Places must not open the toolbar drawer underneath');
      await click('Custom');
      await click('Place name');
      await page.keyboard.press('End');
      await page.keyboard.type(' Annex');
      await click('Save changes');
      await where(id => {
        const saved = JSON.parse(localStorage.getItem('hookecho-settings')).markers[1];
        return saved.id === id && saved.name === 'Work Annex' && saved.icon === 'builtin:place';
      }, work.id);
      await click('Places');
      await click('Edit Work Annex');
      await click('Remove place');
      await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).markers.length === 1);
      await click('Undo remove');
      await where(id => JSON.parse(localStorage.getItem('hookecho-settings')).markers[1]?.id === id, work.id);
      await click('Edit Work Annex');
      await click('Remove place');
      await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).markers.length === 1);
      console.log('Places preserves radii through style changes, pins the current view, and edits or undoes by ID');
      await click('Done');
      await where(() => !globalThis.__hookechoUiTargets.controls['Done']);
      await drawer(true);
      await settings();
      assert(await withoutAdvancedSettings(), 'the Settings index shows categories without settings fields');
      await click('Close controls');
      await click('Radar detail');
      await selectSource('Use Level III radar', 'LevelIII');
      await selectSource('Automatic radar source', 'Auto');
      await click('Close controls');
      await drawer(true);
      await settings();
      await settingPage('Playback');
      for (const slider of ['Frame count', 'Playback speed', 'Hold newest scan']) {
        await targetPoint(page, slider);
      }
      for (const minutes of [30, 15, null]) {
        await click(minutes ? `${minutes} min` : 'Frames');
        await where(minutes => JSON.parse(localStorage.getItem('hookecho-settings')).live_loop_minutes === minutes, minutes);
      }
      await click('Back to settings');
      await settingPage('Warning preferences');
      await targetPoint(page, 'Mute warning tone');
      for (const minutes of [30, 15, 0, 45]) {
        const label = minutes ? `Time marks: ${minutes} min` : 'Warning tracks off';
        await click(label);
        await where(value => JSON.parse(localStorage.getItem('hookecho-settings')).warning_track_minutes === value, minutes);
      }
      console.log('Warning preferences saves each track duration and restores 45 minutes after turning tracks off');
      await click('Back to settings');
      await click('Back to map controls');
      await targetPoint(page, 'Settings');
      await drawer(false);
      await where(() => readTestScene()?.workspace.panes.length === 1);
      assert.equal(await page.evaluate(() => readTestScene().workspace.panes[0].basemap), 'obsidian',
        'live radar without a saved basemap starts on Obsidian');
      assert.equal(await page.evaluate(() => readTestScene().workspace.panes[0].fields_on.includes('mrms.composite-reflectivity')),
        false, 'local radar starts with station data until the mosaic is requested');
      console.log('desktop opens local radar');
      await checkGateFilter('live');
      const switchMosaic = async on => {
        await click('MRMS mosaic');
        await where(on => readTestScene().workspace.panes[0].fields_on.includes('mrms.composite-reflectivity') === on, on);
      };
      let releaseMosaic;
      holdMosaic = new Promise(resolve => { releaseMosaic = resolve; });
      await switchMosaic(true);
      await targetPoint(page, 'Loading MRMS');
      await switchMosaic(false);
      await where(() => !globalThis.__hookechoUiTargets.controls['Loading MRMS']);
      releaseMosaic();
      holdMosaic = undefined;
      assert.equal(mrmsRequests, 1, 'a single pending mosaic lookup was interrupted');
      // A canceled request must not leave the next tap waiting for the two-minute poll.
      await switchMosaic(true);
      await targetPoint(page, 'Retry MRMS');
      assert(mrmsRequests > 1, 're-enabling starts a new lookup');
      const beforeRetry = mrmsRequests;
      await click('Retry MRMS');
      await targetPoint(page, 'Retry MRMS');
      assert(mrmsRequests > beforeRetry, 'Retry starts another lookup without toggling');
      await switchMosaic(false);
      await where(() => !globalThis.__hookechoUiTargets.controls['Retry MRMS']);
      const expectDay = day => where(day => readTestScene().filters.outlook_day === day, day);
      for (const day of [1, 2, 3]) {
        if (day !== 1) await click('Tools');
        await Promise.all([
          page.waitForResponse(response => new URL(response.url()).pathname.endsWith(`/day${day}otlk_cat.lyr.geojson`) && response.ok()),
          click(day === 1 ? 'SPC Outlook' : `SPC outlook Day ${day}`),
        ]);
        await expectDay(day);
        await checkRadarToolbar({day: true});
      }
      await click('SPC Outlook');
      await expectDay(0);
      await click('SPC Outlook');
      await expectDay(3);
      await click('Tools');
      await click('SPC outlook Day 1');
      await expectDay(1);
      await click('SPC Outlook');
      await expectDay(0);
      console.log('local MRMS toggles and SPC loads Days 1–3, remembers the day, and turns off in one tap');
      const checkAnalysisBar = async pin => {
        await targetPoint(page, pin);
        const targets = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
        let right = 0;
        for (const name of ['Choose radar station', pin, '2D map', '3D map', 'Open weather alerts']) {
          assert.equal(targets[name]?.length, 1, `one visible ${name} in Analysis`);
          const [{x, y, w, h}] = targets[name];
          assert(w >= 44 && h >= 44 && x >= right && x + w <= page.viewport().width,
            `${name} must fit without overlapping the preceding action`);
          assert(y >= 0 && y + h <= targets['Analysis map 1'][0].y, `${name} must clear the maps`);
          right = x + w;
        }
        assert(!targets['Analysis forecast tools'], 'No duplicate shortcut in the Analysis header');
        assert.equal(targets['Forecast tools']?.length, 1, 'Forecast tools stays on the top bar');
      };
      const openAnalysis = async site => {
        await mode('Quad Pane');
        await where(site => {
          const scene = readTestScene(), view = scene?.workspace;
          const products = ['Reflectivity', 'Velocity', 'CorrelationCoefficient', 'DifferentialReflectivity'];
          return view?.panes.length === products.length && view.active === 0
            && view.chrome?.analyst_open && !view.chrome.analyst_inspector_open
            && view.link_cameras && view.link_times && scene.lock_source_frame
            && view.panes.every((pane, index) => pane.moment === products[index] && pane.site === site
              && pane.show_radar && pane.show_legend && !pane.srv && !pane.fields_on.length
              && globalThis.__hookechoMapTrace?.frames.some(frame => frame[1] === index));
        }, site);
        for (const n of [1, 2, 3, 4]) await targetPoint(page, `Expand pane ${n}`);
        await checkAnalysisBar('Pin readings at next tap');
      };
      const localStation = await page.evaluate(() => readTestScene().workspace.panes[0].site);
      await openAnalysis(localStation);
      const analysisLink = page.url();
      const headers = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
      for (const n of [1, 2, 3, 4]) {
        const [map] = headers[`Analysis map ${n}`];
        const [product] = headers[`Change product in pane ${n}`];
        const [expand] = headers[`Expand pane ${n}`];
        for (const {x, y, w, h} of [product, expand]) {
          // The center divider can land half a point from egui's rounded button edges.
          assert(x >= map.x - 0.5 && y >= map.y - 0.5 && x + w <= map.x + map.w + 0.5 && y + h <= map.y + map.h + 0.5,
            `Analysis controls fit in pane ${n}`);
        }
        assert(product.x + product.w <= expand.x, `pane ${n} controls do not overlap`);
      }
      await click('Expand pane 2');
      await where(() => {
        const {panes, active} = readTestScene().workspace;
        const controls = globalThis.__hookechoUiTargets.controls;
        return panes.length === 4 && active === 1 && controls['Restore analysis grid']
          && !controls['Change product in pane 1'];
      });
      await click('Restore analysis grid');
      await targetPoint(page, 'Change product in pane 1');
      for (const [code, moment] of [['REF', 'Reflectivity'], ['CC', 'CorrelationCoefficient']]) {
        await click('Change product in pane 3');
        await click(`Use ${code} in this pane`);
        await where(moment => {
          const {workspace, lock_source_frame} = readTestScene();
          const products = ['Reflectivity', 'Velocity', moment, 'DifferentialReflectivity'];
          return workspace.panes.length === 4 && workspace.link_cameras && workspace.link_times && lock_source_frame
            && workspace.panes.every((pane, i) => pane.moment === products[i]);
        }, moment);
      }
      // The warning fixture can cover the entire grid after Show on map.
      // Explicit Pin samples through it without opening the bulletin.
      await click('Pin readings at next tap');
      await checkAnalysisBar('Cancel pin');
      const spot = await targetPoint(page, 'Analysis map 1');
      await tap(spot.x, spot.y);
      await checkAnalysisBar('Clear pinned readings');
      await click('Expand pane 1');
      await targetPoint(page, 'Clear pinned readings');
      await click('Restore analysis grid');
      await click('Clear pinned readings');
      await where(() => !globalThis.__hookechoUiTargets.controls['Clear pinned readings']);
      console.log('Analysis expands and restores panes, changes one product and pins readings across the grid');
      await projection(45);
      assert.equal(await page.$('#storm-volume'), null, 'linked panes stay on the tilted map');
      await projection(0);
      await drawer(true);
      for (const label of ['Analysis products', 'Analysis MRMS', 'Analysis radar tools']) {
        await targetPoint(page, label);
      }
      await drawer(false);
      const previous = await targetPoint(page, 'Previous scan in linked panes');
      const play = await targetPoint(page, 'Play radar loop');
      const next = await targetPoint(page, 'Next scan in linked panes');
      assert(previous.x < next.x && next.x < play.x && Math.abs(play.y-next.y)<2, 'Analysis groups both scan steps beside playback');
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
      const initialLon = await page.evaluate(() => readTestScene().workspace.panes[2].lon);
      await dragMap(Math.round(width * 0.25), Math.round(height * 0.65));
      await where(lon => {
        const {panes, active} = readTestScene().workspace;
        return active === 2 && Math.abs(lon - panes[2].lon) > 0.001
          && panes.every(p => p.lon === panes[2].lon && p.lat === panes[2].lat && p.zoom === panes[2].zoom);
      }, initialLon);
      console.log('four storm products follow the same center and zoom through drags and zooms');
      // Sample the color strip just below each product header on the same paused scan.
      const analysisLegend = async n => {
        await afterPaint();
        const current = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
        const [{x, w}] = current[`Analysis map ${n}`];
        const [{y, h}] = current[`Change product in pane ${n}`];
        const clip = {x: Math.round(x + 65), y: Math.round(y + h + 10), width: Math.floor(w - 70), height: 3};
        // A beyond-viewport capture can move the mobile canvas during the crop.
        return page.screenshot({clip, captureBeyondViewport: false, encoding: 'base64'});
      };
      const dualPolChoice = async (picker, option, cc, zdr) => {
        await click('Map & colors');
        await displayChoice(picker, option);
        await where((cc, zdr) => {
          const palettes = JSON.parse(localStorage.getItem('hookecho-settings')).palettes;
          return (palettes.CC ?? null) === cc && (palettes.ZDR ?? null) === zdr;
        }, cc, zdr);
        await click('Close controls');
        await where(() => !globalThis.__hookechoUiTargets.controls['Basemap']);
      };
      const ccPicker = 'Correlation coefficient palette';
      const zdrPicker = 'Differential reflectivity palette';
      await click('Map & colors');
      await click(ccPicker);
      await click('REF mask Match Rain');
      await savedSetting('dual_pol_mask', 'MatchRain');
      await click(zdrPicker);
      await click('REF mask Valid REF');
      await savedSetting('dual_pol_mask', 'Valid');
      await click('REF mask Off');
      await savedSetting('dual_pol_mask', 'Off');
      await click('Close controls');
      await where(() => !globalThis.__hookechoUiTargets.controls['Basemap']);
      console.log('shared CC and ZDR filter follows Rain, requires valid REF and returns to raw');
      const defaultCC = await analysisLegend(3);
      const defaultZDR = await analysisLegend(4);
      await dualPolChoice(ccPicker, 'NWS St. Louis CC', 'builtin:NWS St. Louis CC', null);
      const stLouisCC = await analysisLegend(3);
      assert.notEqual(stLouisCC, defaultCC, 'NWS St. Louis CC recolors the CC legend');
      assert.equal(await analysisLegend(4), defaultZDR, 'changing CC preserves ZDR');
      await dualPolChoice(zdrPicker, 'ROC ZDR MOD', 'builtin:NWS St. Louis CC', 'builtin:ROC ZDR MOD');
      const rocZDR = await analysisLegend(4);
      assert.notEqual(rocZDR, defaultZDR, 'ROC ZDR MOD recolors the ZDR legend');
      assert.equal(await analysisLegend(3), stLouisCC, 'changing ZDR preserves CC');
      await dualPolChoice(ccPicker, 'Russian CC', null, 'builtin:ROC ZDR MOD');
      assert.equal(await analysisLegend(3), defaultCC, 'Russian CC restores the default CC legend');
      assert.equal(await analysisLegend(4), rocZDR, 'resetting CC preserves ZDR');
      await dualPolChoice(zdrPicker, 'WDT CU ZDR', null, null);
      assert.equal(await analysisLegend(4), defaultZDR, 'WDT CU ZDR restores the default ZDR legend');
      console.log('CC and ZDR palettes persist, recolor and reset independently in Analysis');
      // A temporary comparison must not become the layout for the next visit.
      await click('Change product in pane 3');
      await click('Use REF in this pane');
      await where(() => readTestScene().workspace.panes[2].moment === 'Reflectivity');
      await click('Pin readings at next tap');
      await targetPoint(page, 'Cancel pin');
      const sample = await targetPoint(page, 'Analysis map 3');
      await tap(sample.x, sample.y);
      await targetPoint(page, 'Clear pinned readings');
      await click('Expand pane 3');
      await targetPoint(page, 'Restore analysis grid');
      const expectNational = (hour = 0) => where(hour => {
        const scene = readTestScene();
        const view = scene?.workspace;
        const pane = view?.panes[0];
        return view?.panes.length === 1 && pane.show_radar === false
          && pane.fields_on.includes('mrms.composite-reflectivity') === (hour === 0)
          && pane.fields_on.includes('model.hrrr.composite-reflectivity') === (hour > 0)
          && (hour === 0 || scene.products.hrrr_fcst_hour === hour)
          && view.overlays_on.includes('Fronts') && scene.filters.outlook_day === 0;
      }, hour);
      // The fixture has no GFS run. Each new visit should retry the jet and
      // open the live map with its layer switches available.
      const openNational = async () => {
        await Promise.all([
          page.waitForRequest(request => request.url().includes('noaa-gfs-bdp-pds.s3.amazonaws.com')
            && request.url().endsWith('.pgrb2.0p25.f000.idx')),
          mode('National Overview'),
        ]);
        await expectNational();
        await targetPoint(page, 'Weather legend');
        await targetPoint(page, 'Jet stream');
        const national = await targetPoint(page, 'National Overview');
        const controls = await targetPoint(page, 'Edit top bar');
        assert(national.x < controls.x && national.y < controls.y,
          'Clearline keeps views above the tools on desktop');
      };
      const beforeNational = mrmsRequests;
      await openNational();
      assert.equal(hrrrRequests.length, 0, 'live radar does not download HRRR');
      await click('Weather legend');
      await click('Close weather legend');
      await where(() => !globalThis.__hookechoUiTargets.controls['Close weather legend']);
      await click('Jet stream');
      await click('Fronts and pressure');
      await where(() => !readTestScene().workspace.overlays_on.includes('Fronts'));
      await click('Jet stream');
      await click('Fronts and pressure');
      await expectNational();
      await click('Collapse national controls');
      await targetPoint(page, 'Expand national controls');
      await click('Expand national controls');
      console.log('national MRMS has surface analysis and starts with outlooks off');
      // A non-default center catches source switches that reopen the national map.
      await waitForNationalCamera();
      const [, nationalLon] = await mapPosition();
      await dragMap(Math.round(width / 2), Math.round(height / 2));
      await where(lon => Math.abs(readTestScene().workspace.panes[0].lon - lon) > 0.001, nationalLon);
      await waitForNationalCamera();
      const nationalPosition = await mapPosition();
      await click('HRRR forecast');
      await targetPoint(page, 'Pause loop');
      await targetPoint(page, 'Retry national data');
      await click('HRRR short loop');
      await expectNational(3);
      assert.deepEqual(await mapPosition(), nationalPosition, 'HRRR opens at +3h without recentering');
      await targetPoint(page, 'Retry national data');
      assert.equal(await page.evaluate(() => Boolean(document.querySelector('[data-target="Jet stream"]') ||
        globalThis.__hookechoUiTargets.controls['Jet stream'])),
        false, 'HRRR hides the live jet stream control');
      const attempts = hrrrRequests.length;
      assert(hrrrRequests.some(path => path.endsWith('wrfsfcf03.grib2.idx')), 'requested the selected HRRR grid');
      await click('Retry national data');
      await targetPoint(page, 'Retry national data');
      assert(hrrrRequests.length > attempts, 'retry requested a fresh forecast');
      hrrrAvailable = true;
      await click('Play HRRR loop');
      await targetPoint(page, 'Pause HRRR loop');
      // A later lead followed by +3h verifies wraparound without relying on frame timing.
      await expectNational(6);
      await expectNational(18);
      await expectNational(3);
      assert.deepEqual(await mapPosition(), nationalPosition, 'forecast animation keeps the panned camera');
      const grids = hrrrRequests.map(path => path.match(/^(.*wrfsfcf)(\d{2})\.grib2$/)).filter(Boolean);
      assert.deepEqual(grids.map(([, , hour]) => hour).sort(), ['03', '06', '09', '12', '18']);
      assert.equal(new Set(grids.map(([, run]) => run)).size, 1, 'loop uses one model run');
      await click('Pause HRRR loop');
      await targetPoint(page, 'Play HRRR loop');
      await click('Play HRRR loop');
      await targetPoint(page, 'Pause HRRR loop');
      for (const hour of [6, 9, 12, 18]) {
        await click(`Forecast hour ${hour}`);
        await targetPoint(page, 'Play HRRR loop');
        await expectNational(hour);
        assert.deepEqual(await mapPosition(), nationalPosition, `HRRR +${hour}h keeps the national camera`);
      }
      const forecastLink = page.url();
      await click('Play HRRR loop');
      await targetPoint(page, 'Pause HRRR loop');
      await click('Live radar');
      await expectNational();
      assert.deepEqual(await mapPosition(), nationalPosition, 'returning to MRMS keeps the national camera');
      await click('HRRR forecast');
      await targetPoint(page, 'Pause loop');
      await click('HRRR short loop');
      await targetPoint(page, 'Pause HRRR loop');
      await click('Pause HRRR loop');
      await targetPoint(page, 'Play HRRR loop');
      assert.equal(await page.evaluate(() => Boolean(document.querySelector('[data-target="Retry national data"]') ||
        globalThis.__hookechoUiTargets.controls['Retry national data'])),
        false, 'a successful loop clears the previous single-hour failure');
      await click('Live radar');
      await expectNational();
      console.log('national HRRR loops, pauses and stops on a manual forecast hour or a switch to MRMS');
      await click('Jet stream');
      await click('Fronts and pressure');
      await where(() => !readTestScene().workspace.overlays_on.includes('Fronts'));
      await click('Weather legend');
      await targetPoint(page, 'Close weather legend');
      // The view switch remains available with Controls open and dismisses the drawer.
      await drawer(true);
      await openAnalysis(localStation);
      console.log('Analysis reopens from National Overview with the default grid and no pin');
      await mode('Local radar');
      await where(() => readTestScene()?.workspace.panes[0].show_radar === true);
      await openNational();
      console.log('National Overview reopens on live MRMS with both weather layers and the Clearline toolbar');
      // Pick a point inside the synthetic warning, well away from any radar marker.
      await waitForNationalCamera();
      await tapMap([-92.4, 40.1]);
      await where(() => {
        const view = readTestScene()?.workspace;
        return view?.panes.length === 1 && view.panes[0].show_radar === true && view.panes[0].zoom > 3.5
          && readTestScene()?.time_mode === 'live';
      });
      await targetPoint(page, 'All alerts');
      await click('Close alert panel');
      await where(() => !globalThis.__hookechoUiTargets.controls['Close alert panel']);
      await assertNoAlertPreview();
      console.log('warning tap opened live local radar and its full bulletin');
      await selectSite('KINX', 1);
      console.log('local map marker switches the live radar');
      await openAnalysis('KINX');
      await selectSite('KTLX', 4);
      console.log('Analysis map marker switches all four linked radars');
      await mode('National Overview');
      await waitForNationalCamera();
      await selectSite('KFWS', 1);
      console.log('national map marker opens the selected live radar');
      await page.evaluate(hash => { location.hash = hash; }, archiveHash);
      await where(() => readTestScene()?.time_mode === 'exact');
      await targetPoint(page, 'Go live');
      await tapMap([-98.4, 35.1]);
      assert.equal(await page.evaluate(() => Boolean(globalThis.__hookechoUiTargets.controls['Recent rainfall'])), false);
      const position = await mapPosition();
      // Use a paused archive scan so changes to the legend can only come from the palette.
      await where(() => readTestScene()?.radar_sources?.[0]?.object);
      await drawer(true);
      await settings();
      await settingPage('Display');
      await click('Show each radar gate with a sharp edge');
      await where(() => readTestScene()?.workspace.panes[0].smooth === false);
      await click('Blend neighboring radar gates');
      await where(() => readTestScene()?.workspace.panes[0].smooth === true);
      await click('Choose map and radar colors');
      await targetPoint(page, "Rain intensity palette: Ben's BR");
      await click('Back to display');
      await targetPoint(page, 'Radar opacity');
      await drawer(false);
      await click('Map & colors');
      await targetPoint(page, 'Basemap');
      for (const style of ['Beacon', 'Focus', 'Diamond', 'Sweep']) {
        await click('Radar site marker');
        await click(`Site marker: ${style}`);
        await where(value => JSON.parse(localStorage.getItem('hookecho-settings')).site_marker === value,
          style.toLowerCase());
        assert.deepEqual(await mapPosition(), position, `${style} keeps the same station and camera`);
      }
      await click('Basemap');
      for (const name of ['Obsidian', 'Nocturne', 'Copper', 'Tidal', 'Frost', 'Light', 'Highway Spine']) {
        // The theme selector shares this scroll area with the manual maps.
        // Scroll the actual picker without moving the radar underneath.
        if (name === 'Light' || name === 'Highway Spine') {
          const {x, y} = await targetPoint(page, 'Basemap: Copper');
          await page.mouse.move(x, y);
          await page.mouse.wheel({deltaY: name === 'Light' ? 130 : -130});
          await afterPaint();
        }
        await click(`Basemap: ${name}`);
        await where(slug => readTestScene()?.workspace.panes[0].basemap === slug
          && JSON.parse(localStorage.getItem('hookecho-settings')).basemap === slug,
          name.toLowerCase().replaceAll(' ', '-'));
        assert.deepEqual(await mapPosition(), position, `${name} keeps the same radar site, center and zoom`);
      }
      const legend = async () => {
        // The drawer temporarily hides the scale. Sample the painted strip clear of the ticks.
        await click('Close controls');
        await where(() => !globalThis.__hookechoUiTargets.controls['Basemap']);
        const {x, y} = await targetPoint(page, 'Radar color scale');
        await afterPaint();
        const clip = {x: Math.round(x + 14), y: Math.round(y - 70), width: 4, height: 160};
        // Closing the drawer recreates the egui Area. Its fade can still be
        // running after the target is available, especially on software GPUs.
        const sample = () => page.screenshot({clip, captureBeyondViewport: false, encoding: 'base64'});
        let strip = await sample();
        for (let i = 0; i < 10; i++) {
          await afterPaint();
          const next = await sample();
          if (next === strip) break;
          assert(i < 9, 'the radar color scale should settle after closing the drawer');
          strip = next;
        }
        await click('Map & colors');
        await targetPoint(page, 'Basemap');
        return strip;
      };
      const defaultLegend = await legend();
      await displayChoice('Rain intensity palette', 'Colorblind-safe (viridis)');
      await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).palettes.REF === 'builtin:Colorblind-safe (viridis)');
      const rainLegend = await legend();
      assert.notEqual(rainLegend, defaultLegend, 'the rain intensity legend recolors on the displayed scan');
      await displayChoice('Velocity palette', 'High contrast (velocity)');
      await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).palettes.VEL === 'builtin:High contrast (velocity)');
      assert.equal(await legend(), rainLegend, 'the velocity palette does not change rain intensity');
      await displayChoice('Rain intensity palette', "Ben's BR");
      await where(() => !JSON.parse(localStorage.getItem('hookecho-settings')).palettes.REF);
      assert.equal(await legend(), defaultLegend, "Ben's BR restores the default rain intensity legend");
      await displayChoice('Velocity palette', 'SamBV');
      await where(() => !JSON.parse(localStorage.getItem('hookecho-settings')).palettes.VEL);
      await click('Close controls');
      await where(() => !globalThis.__hookechoUiTargets.controls['Basemap']);
      assert.equal(await page.evaluate(() => readTestScene().workspace.panes[0].moment), 'Reflectivity');
      console.log('basemaps persist and per-product palettes recolor the displayed legend');

      await click('Go live');
      await where(() => readTestScene()?.time_mode === 'live' && !globalThis.__hookechoUiTargets.controls['Go live']);
      assert.deepEqual(await mapPosition(), position);
      console.log('archive returns to live without moving the map and ordinary taps open no point comparison');
      await searchAddress('live');
      console.log('address search preserves a paused archive and selects the nearest radar when live');
      // Exercise the browser's location API in this isolated test context only.
      await page.setGeolocation({longitude: -97.51, latitude: 35.47, accuracy: 15});
      await context.overridePermissions(new URL(base).origin, ['geolocation']);
      await click('Locate with GPS');
      await click('Set as Home');
      await click('Home radius 50 mi');
      await click('Place name');
      await page.keyboard.type('Test home');
      await click('Save place');
      await where(() => JSON.parse(localStorage.getItem('hookecho-settings')).markers.length === 2);
      const saved = await page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).markers);
      assert(!saved[0].home && saved[0].id === 'home', 'the previous Home remains a saved place');
      assert(saved[1].home && saved[1].name === 'Test home' && saved[1].alert_radius_mi === 50);
      assert.equal(saved[1].lat, 35.47);
      assert.equal(saved[1].lon, -97.51);
      await click('Places');
      await targetPoint(page, 'Edit Test home');
      await click('Clear location');
      await where(() => !globalThis.__hookechoUiTargets.controls['Done']);
      const afterClear = await page.evaluate(() => JSON.parse(localStorage.getItem('hookecho-settings')).markers);
      assert.deepEqual(afterClear, saved, 'clearing a selection leaves both saved places intact');
      console.log('device location creates a single Home and retains the previous place');
      assert(mrmsRequests > beforeNational, 'national mode requested the MRMS mosaic');
      await page.goto(forecastLink, {waitUntil: 'domcontentloaded'});
      await page.reload({waitUntil: 'domcontentloaded'});
      await targetPoint(page, 'Forecast hour 18');
      await waitForNationalCamera();
      await expectNational(18);
      // Scene coordinates round-trip through Mercator projection on reload.
      const restored = await mapPosition();
      assert.equal(restored[0], null);
      for (const i of [1, 2, 3]) {
        assert(Math.abs(restored[i] - nationalPosition[i]) < 1e-9, 'a shared forecast keeps the panned position');
      }
      console.log('reloading a national forecast restores its hour, map and controls');
      await page.goto(analysisLink, {waitUntil: 'domcontentloaded'});
      await page.reload({waitUntil: 'domcontentloaded'});
      await targetPoint(page, 'Expand pane 4');
      await checkAnalysisBar('Pin readings at next tap');
      console.log('a shared Analysis scene opens with the default top bar');
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  }
} finally {
  await browser.close();
}
