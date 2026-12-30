// HOOKECHO_BASE_URL=http://127.0.0.1:4357/ INTERFACE_SHOTS=/tmp/gallery node scripts/web/interface-gallery.mjs [desktop|phone|embed]
import assert from 'node:assert/strict';
import {mkdir} from 'node:fs/promises';
import puppeteer from 'puppeteer';
import {fixtureRadar} from './fixtures/radar.mjs';
import {installUiTargets, targetPoint} from './fixtures/ui.mjs';

const base = new URL(process.env.HOOKECHO_BASE_URL ?? 'http://127.0.0.1:4357/');
base.search = base.hash = '';
const shots = process.env.INTERFACE_SHOTS;
if (shots) await mkdir(shots, {recursive: true});
const products = ['Reflectivity', 'Velocity', 'CorrelationCoefficient', 'DifferentialReflectivity'];

async function exercise(context, device) {
  const phone = device === 'phone';
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', e => errors.push(e.message));
  page.on('console', m => {
    if (/panicked at|unreachable executed/i.test(m.text())) errors.push(m.text().slice(0, 240));
  });
  await page.setViewport(phone ? {width: 393, height: 852, deviceScaleFactor: 2, isMobile: true, hasTouch: true}
    : {width: 1392, height: 960});
  await page.setBypassServiceWorker(true);
  await installUiTargets(page);
  await page.evaluateOnNewDocument(() => {
    Object.defineProperty(navigator, 'gpu', {value: undefined});
    // Some touch browsers expose a coarse primary pointer but zero touch points.
    // Exercise that case through the portrait → landscape rotation below.
    if (matchMedia('(pointer: coarse)').matches) {
      Object.defineProperty(navigator, 'maxTouchPoints', {value: 0});
    }
    globalThis.readTestScene = () => location.hash.startsWith('#scene=')
      ? JSON.parse(atob(location.hash.slice(7).replaceAll('-', '+').replaceAll('_', '/'))) : null;
    if (location.protocol === 'about:' || localStorage.getItem('hookecho-settings')) return;
    // Omit layout and colorway so this exercises the shipping defaults.
    localStorage.setItem('hookecho-settings', JSON.stringify({
      setup_done: true, seeded_workspaces: true, default_site: 'KDMX', mute_alerts: true,
      radar_feed: 'ArchiveOnly', radar_data_level: 'LevelII',
      markers: [{id: 'home', name: 'Home', lon: -93.65, lat: 41.60, home: true, alert_radius_mi: 20}],
    }));
  });
  // Historical KDMX sweep with synthetic listing times. Never depend on today's storm coverage.
  await fixtureRadar(page, {
    emptyOverlays: true, forecast: true, loopFrames: true, frameCount: 3, vector: true,
    mrmsResponse: () => ({status: 404, body: 'No matching mosaic'}),
    vectorResponse: () => ({status: 200, contentType: 'application/json',
      body: JSON.stringify({tiles: [base.origin + '/vector-fixture/{z}/{x}/{y}.pbf']})}),
    warningArchiveResponse: () => ({status: 200, contentType: 'application/geo+json',
      body: JSON.stringify({type: 'FeatureCollection', features: []})}),
  });

  const settle = () => page.evaluate(() => new Promise(resolve =>
    requestAnimationFrame(() => requestAnimationFrame(resolve))));
  const visible = async name => {
    const {x, y} = await targetPoint(page, name); // Also rejects duplicate controls.
    assert(x > 0 && x < page.viewport().width && y > 0 && y < page.viewport().height,
      device + ': ' + name + ' outside viewport');
    return {x, y};
  };
  const click = async name => {
    // Allow a new egui modal to center after its initial sizing pass.
    await targetPoint(page, name);
    await settle();
    const {x, y} = await visible(name);
    if (phone) await page.touchscreen.tap(x, y);
    else await page.mouse.click(x, y, {delay: 55});
    await settle();
  };
  const hidden = name => page.waitForFunction(name => !globalThis.__hookechoUiTargets.controls[name], {}, name);
  const snapshot = async name => {
    if (shots) await page.screenshot({path: `${shots}/${device}-${name}.png`});
  };
  // Sample the painted desktop controls at 1x. Ignore antialiased edges and icon cutouts.
  const accentPixels = async (names, color, header = false) => {
    const clip = header ? {x: 0, y: 0, width: page.viewport().width, height: 58} : undefined;
    const png = await page.screenshot({clip, encoding: 'base64'});
    return page.evaluate(async (names, color, png) => {
      const bytes = Uint8Array.from(atob(png), c => c.charCodeAt(0));
      const image = await createImageBitmap(new Blob([bytes], {type: 'image/png'}));
      const ctx = new OffscreenCanvas(image.width, image.height).getContext('2d');
      ctx.drawImage(image, 0, 0);
      image.close();
      const tolerance = color === 'black' ? 1 : 20;
      const [r, g, b] = {black: [0, 0, 0], green: [57, 255, 20], red: [255, 67, 67], yellow: [248, 234, 112]}[color];
      return names.map(name => {
        const [{x, y, w, h}] = globalThis.__hookechoUiTargets.controls[name];
        const {data} = ctx.getImageData(x, y, w, h);
        let count = 0;
        for (let i = 0; i < data.length; i += 4) {
          if (Math.abs(data[i] - r) < tolerance && Math.abs(data[i + 1] - g) < tolerance
            && Math.abs(data[i + 2] - b) < tolerance) count++;
        }
        return count;
      });
    }, names, color, png);
  };
  const checkInset = async () => {
    for (const name of ['Hide shortcuts', 'Edit top bar', 'Layers', 'Forecast tools', 'Open weather alerts',
      '3D map', 'Dual Pane', 'Quad Pane', 'Choose radar product', 'Radar color scale', 'Pin a reading']) {
      await visible(name);
    }
    await hidden('Switch interface');
    await hidden('Close interface gallery');
    await hidden('Expand map');
    await settle();
  };
  const linked = count => page.waitForFunction(expected => {
    const scene = globalThis.readTestScene();
    if (!scene) return false;
    const w = scene.workspace;
    return w.link_times && w.link_cameras && scene.lock_source_frame && w.panes.length === expected.length
      && w.panes.every((p, i) => p.moment === expected[i] && p.show_radar && p.site === 'KDMX');
  }, {}, products.slice(0, count));
  const testFilterScale = async () => {
    const station = 'Choose radar station', scale = 'Adjust station gate filter';
    // The longer archive timestamp must not squeeze the scale out of the panel.
    await page.waitForFunction(() => globalThis.readTestScene()?.radar_sources?.[0]?.object);
    await visible(station);
    await visible(scale);
    await settle();
    const controls = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
    const [site] = controls[station], [rail] = controls[scale];
    assert(rail.y >= site.y + site.h - 1 && rail.h >= 24,
      'the station filter stays below the site');
    const [product] = controls['Choose radar product'];
    const [legend] = controls['Radar color scale'];
    const [zoom] = controls['Zoom out'];
    const [play] = controls['Play radar loop'];
    assert(product.y === rail.y && product.x < rail.x && product.y < 120,
      'the product shares the station controls row');
    assert(legend.x > page.viewport().width * 0.9 && legend.y >= zoom.y + zoom.h
      && legend.y + legend.h < play.y, 'the scale fits between zoom and playback on the right');
    for (const name of ['Open weather alerts', '2D map', '3D map']) {
      const [other] = controls[name];
      for (const rect of [site, rail]) {
        assert(rect.x + rect.w <= other.x || other.x + other.w <= rect.x
          || rect.y + rect.h <= other.y || other.y + other.h <= rect.y,
          'the station panel must not overlap ' + name);
      }
    }
    await snapshot('filter-scale');
    const midnight = [station, 'Choose radar product', 'Layers', 'Dual Pane', 'Edit top bar'];
    const black = await accentPixels(midnight, 'black');
    for (const [i, name] of midnight.entries()) {
      const [{w, h}] = controls[name];
      assert(black[i] > w * h * 0.5, name + ' should have an OLED black background');
    }
    assert((await accentPixels(['Choose radar product'], 'yellow'))[0] > 12,
      'the Inset product label uses yellow');
    // Paused archive, active playback, then paused again with the pointer over the button.
    const checkButton = async (name, color) => {
      await visible(name);
      assert((await accentPixels([name], color))[0] > 750, name + ' should be ' + color);
    };
    await checkButton('Play radar loop', 'green');
    await click('Play radar loop');
    await checkButton('Pause radar loop', 'red');
    await snapshot('playing');
    await click('Pause radar loop');
    await checkButton('Play radar loop', 'green');
    await click(station);
    await visible('Radar site search');
    await click('Close');
    await hidden('Radar site search');

    // The scale should open the station slider directly, even on a phone.
    const expectGate = expected => page.waitForFunction(expected => {
      const pane = globalThis.readTestScene()?.workspace.panes[0];
      const gate = pane?.thresholds.find(([moment]) => moment === 'Reflectivity')?.[1] ?? null;
      return pane?.site === 'KDMX' && pane.moment === 'Reflectivity'
        && gate === JSON.parse(localStorage.getItem('hookecho-settings')).gate_filter_dbz
        && (expected === 'raised' ? gate > 16 : gate === expected);
    }, {}, expected);
    for (const [action, gate, shot] of [
      ['Gate filter', 'raised', 'raised-filter'], // Slider midpoint is above 16 dBZ.
      ['Turn off gate filter', null, 'filter-off'],
      ['Reset gate filter', 16],
    ]) {
      await click(scale);
      if (gate === 'raised') {
        await visible('Gate filter');
        await settle();
        const targets = await page.evaluate(() => globalThis.__hookechoUiTargets.controls);
        const [back] = targets['Back to map controls'];
        // A full-height phone picker temporarily replaces the station card.
        const filter = targets[scale]?.[0];
        assert((phone && !filter) || filter.y + filter.h < back.y || filter.x + filter.w < back.x,
          'the color picker must not partially cover the station scale');
        await snapshot('filter-menu');
      }
      await click(action);
      await expectGate(gate);
      await click('Close controls');
      await hidden('Gate filter');
      if (shot) await snapshot(shot);
    }
    const viewport = page.viewport();
    if (phone) {
      await page.setViewport({...viewport, width: 640, height: 360});
      await page.waitForFunction(() => {
        const c = globalThis.__hookechoUiTargets.controls;
        const rail = c['Adjust station gate filter']?.[0];
        const legend = c['Choose radar product']?.[0];
        return rail && legend && rail.x > 200 && rail.y + rail.h < legend.y;
      });
      await snapshot('short-scale');
      await click(scale);
      await visible('Gate filter');
      await hidden('Map controls');
      await snapshot('short-picker');
      await click('Close controls');
      await visible('Map controls');
    } else {
      // On short desktops the selector lives inside the palette scroll area.
      // A prior MRMS edit must never redirect the station scale to that filter.
      await page.setViewport({...viewport, width: 1160, height: 480});
      await settle();
      await click('MRMS mosaic');
      await click(scale);
      await click('MRMS gate filter');
      await visible('Turn on gate filter');
      await click('Close controls');
      await hidden('Gate filter');
      await click(scale);
      await visible('Turn off gate filter');
      await snapshot('station-with-mrms');
      await click('Close controls');
      await click('MRMS mosaic');
    }
    await page.setViewport(viewport);
    await settle();
  };
  try {
    const url = new URL(base);
    url.hash = 'goto=KDMX,-93.72,41.73,8,2022-03-05T17:01:00Z';
    if (device === 'embed') url.search = '?embed';
    await page.goto(url.href, {waitUntil: 'domcontentloaded'});
    await page.waitForFunction(() => !document.getElementById('boot'), {timeout: 90000});
    if (device === 'embed') {
      // The compact iframe draws the glyph itself rather than a filled button.
      for (const [action, color] of [['Play', 'green'], ['Pause', 'red']]) {
        const name = action + ' radar loop';
        await visible(name);
        await settle();
        assert((await accentPixels([name], color))[0] > 35, name + ' should be ' + color);
        await snapshot(action);
        await click(name);
      }
      await visible('Play radar loop');
      assert.deepEqual(errors, []);
      console.log('Passed embedded playback controls');
      return;
    }
    if (phone) {
      const show = async name => {
        await click('Switch interface');
        await visible('Close sheet');
        if (name === 'Arc') await snapshot('gallery');
        await click(name);
        await hidden('Close sheet');
        await page.waitForFunction(layout => {
          const s = JSON.parse(localStorage.getItem('hookecho-settings'));
          return s.phone_layout === layout && s.layout === 'Sweep' && s.colorway === 'Midnight';
        }, {}, name);
        await visible('Switch interface');
        await visible('More tools');
        await snapshot(name);
      };
      await visible('Choose radar product');
      await page.waitForFunction(() => globalThis.readTestScene()?.radar_sources?.[0]?.object);
      await snapshot('Midnight');
      await click('Station');
      await click('Adjust station gate filter');
      await visible('Gate filter');
      await click('Close controls');
      await hidden('Gate filter');
      await click('Choose radar product');
      await click('Velocity');
      await page.waitForFunction(() => globalThis.readTestScene()?.workspace.panes[0].moment === 'Velocity');
      await click('Choose radar product');
      await click('Rain intensity (reflectivity)');
      await hidden('Rain intensity (reflectivity)');
      await page.waitForFunction(() => globalThis.readTestScene()?.workspace.panes[0].moment === 'Reflectivity');
      await show('Arc');
      const x = (await visible('Quick actions')).x;
      await click('Switch hand');
      assert((await visible('Quick actions')).x < x, 'Arc fan mirrors for left hand');
      await click('Quick actions');
      await hidden('Layers');
      await click('Quick actions');
      await visible('Layers');
      await show('Beacon');
      await visible('Radius');
      await show('Reel');
      await visible('Forecast');
      await show('Tandem');
      await linked(2);
      await click('Swap panes');
      await click('Choose panes');
      await click('Four panes');
      await linked(4);
      await snapshot('quad');
      await show('Midnight');
      await page.waitForFunction(() => globalThis.readTestScene()?.workspace.panes.length === 1);
      await click('More tools');
      await snapshot('More');
      await click('Edit shortcuts');
      await click('1    Layers');
      await click('Places');
      await click('Close sheet');
      await visible('Places');
      await hidden('Layers');
      await click('More tools');
      await click('Edit shortcuts');
      await click('Restore layout shortcuts');
      await visible('1    Layers');
      await click('Close sheet');
      await visible('Layers');
      await hidden('Places');
      // Device pixels must not shrink the logical viewport or the touch targets.
      await page.setViewport({width: 320, height: 568, deviceScaleFactor: 3, isMobile: true, hasTouch: true});
      await page.waitForFunction(() => Math.abs(document.getElementById('hookecho').width - 960) <= 1);
      await visible('Choose radar product');
      await click('Switch interface');
      await click('Arc');
      await visible('Quick actions');
      await page.setViewport({width: 844, height: 390, deviceScaleFactor: 3, isMobile: true, hasTouch: true});
      await page.waitForFunction(() => Math.abs(document.getElementById('hookecho').width - 2532) <= 1);
      await visible('Switch interface');
      await visible('More tools');
      await hidden('Dual Pane');
      await settle();
      await snapshot('landscape');
      assert.deepEqual(errors, []);
      console.log('Passed mobile interface gallery');
      return;
    }
    await checkInset();
    await testFilterScale();
    await click('Toggle Field mode');
    await visible('Field Target');
    await visible('Pick target');
    await settle();
    const [pick] = await accentPixels(['Pick target'], 'green');
    assert(pick > 1000, 'Compass target action must match the active Radar tab');
    await snapshot('compass');
    const fieldTabs = ['Field Target', 'Field Watch', 'Field Route', 'Field Log', 'Field Offline'];
    for (const selected of fieldTabs) {
      if (selected !== 'Field Target') await click(selected);
      const counts = await accentPixels(fieldTabs, 'green');
      assert.deepEqual(fieldTabs.filter((_, i) => counts[i] > 10), [selected],
        'only the selected Compass tab should match the active Radar tab');
    }
    await click('Close controls');
    await hidden('Field Target');
    await page.focus('#hookecho');
    for (const shift of [false, true]) {
      if (shift) await page.keyboard.down('Shift');
      await page.keyboard.press('KeyI');
      if (shift) await page.keyboard.up('Shift');
      await settle();
      await checkInset();
    }
    await click('Pin a reading');
    const {width, height} = page.viewport();
    await page.mouse.move(width * 0.43, height * 0.43);
    await settle();
    await page.mouse.click(width * 0.43, height * 0.43, {delay: 70});
    await click('Clear pinned readings');
    // Check the painted selection on the default OLED theme, including the return from National.
    const tabs = ['Local radar', 'Dual Pane', 'Quad Pane', 'National Overview'];
    for (const selected of [...tabs, 'Local radar']) {
      await click(selected);
      // The React selection follows the next radar frame. Let the label color
      // finish transitioning before sampling the pixels of both tabs.
      await page.waitForFunction(label => {
        const button = document.querySelector('.rr-views [aria-pressed=true]');
        return button?.ariaLabel === label && getComputedStyle(button).color === 'rgb(57, 255, 20)';
      }, {}, selected === 'Local radar' ? 'Radar' : selected.split(' ')[0]);
      await settle();
      const counts = await accentPixels(tabs, 'green', true);
      assert.deepEqual(tabs.filter((_, i) => counts[i] > 24), [selected],
        'only the active view has a neon green selection');
    }
    await checkInset();
    // A retired desktop layout must not replace Inset on the next visit.
    await page.evaluate(() => {
      const settings = JSON.parse(localStorage.getItem('hookecho-settings'));
      localStorage.setItem('hookecho-settings', JSON.stringify({...settings,
        layout: 'Prism', colorway: 'Dusk', phone_layout: 'Tandem'}));
    });
    await page.goto('about:blank');
    await page.goto(base.href, {waitUntil: 'domcontentloaded'});
    await checkInset();
    await snapshot('Inset');
    // Opening a saved profile is read-only. Commit an edit before checking the persisted layout.
    await click('Adjust station gate filter');
    await click('Turn off gate filter');
    await click('Close controls');
    await hidden('Gate filter');
    await click('Choose radar product');
    for (const product of ['Show rain intensity', 'Show particle similarity', 'Show drop shape']) {
      await visible(product);
    }
    await click('Show velocity');
    await page.waitForFunction(() => globalThis.readTestScene()?.workspace.panes[0].moment === 'Velocity');
    await hidden('Adjust station gate filter');
    await visible('Choose radar station');
    await visible('Product colors');
    await visible('Radar color scale');
    await page.waitForFunction(() => {
      const s = JSON.parse(localStorage.getItem('hookecho-settings'));
      return s.setup_done && s.layout === 'Sweep' && s.colorway === 'Dusk'
        && s.phone_layout === 'Tandem' && s.default_site === 'KDMX';
    });
    assert.deepEqual(errors, []);
    console.log('Passed Inset and saved desktop layout migration on ' + device);
  } catch (error) {
    console.error(device, errors, await page.evaluate(() => ({
      layout: JSON.parse(localStorage.getItem('hookecho-settings'))?.layout,
      visible: Object.keys(globalThis.__hookechoUiTargets?.controls ?? {}),
    })));
    await snapshot('failure');
    throw error;
  }
}

const browser = await puppeteer.launch({headless: true, executablePath: process.env.CHROME_BIN,
  args: ['--no-sandbox', '--mute-audio', '--enable-unsafe-swiftshader', '--use-gl=angle', '--use-angle=swiftshader']});
try {
  for (const device of process.argv.length > 2 ? process.argv.slice(2) : ['desktop', 'phone', 'embed']) {
    assert(['desktop', 'phone', 'embed'].includes(device), 'Expected desktop, phone or embed');
    const context = await browser.createBrowserContext();
    try { await exercise(context, device); }
    finally { await context.close(); }
  }
} finally {
  await browser.close();
}
