import assert from 'node:assert/strict';

// Read-only geometry from egui's named controls; actions use the browser's real input events.
export async function installUiTargets(page) {
  await page.evaluateOnNewDocument(() => {
    globalThis.__hookechoUiTargets = {pass: -1, controls: {}};
    globalThis.__hookechoUiTarget = (name, pass, x, y, w, h, scale) => {
      const targets = globalThis.__hookechoUiTargets;
      if (targets.pass !== pass) { targets.pass = pass; targets.controls = {}; }
      if (w > 0 && h > 0) (targets.controls[name] ??= []).push({x, y, w, h, scale});
    };
  });
}

export async function targetPoint(page, name) {
  // A frame can replace egui's target list between two browser calls.
  // Capture the geometry in the same frame that finds the target.
  let targets;
  try {
    const handle = await page.waitForFunction(name => {
      const button = document.querySelector('[data-target="' + CSS.escape(name) + '"]');
      if (button) {
        button.scrollIntoView({block: 'nearest'});
        const rect = button.getBoundingClientRect();
        return [{x: rect.left + rect.width / 2, y: rect.top + rect.height / 2}];
      }
      const canvas = document.getElementById('hookecho');
      const controls = globalThis.__hookechoUiTargets?.controls[name];
      if (!canvas || !controls?.length || !canvas.width || !canvas.height) return false;
      const rect = canvas.getBoundingClientRect();
      return controls.map(({x, y, w, h, scale}) => ({
        x: rect.left + (x + w / 2) * scale * rect.width / canvas.width,
        y: rect.top + (y + h / 2) * scale * rect.height / canvas.height,
      }));
    }, {timeout: 15000}, name);
    try {
      targets = await handle.jsonValue();
    } finally {
      await handle.dispose();
    }
  } catch (error) {
    const available = await page.evaluate(() => Object.keys(globalThis.__hookechoUiTargets?.controls ?? {}));
    throw new Error(`Control ${name} not found; visible: ${available.join(', ')}`, {cause: error});
  }
  assert.equal(targets.length, 1, `expected one visible control named ${name}`);
  return targets[0];
}
// A newly centered dialog or a resized viewport can report the previous
// position. Require a steady center before sending a real pointer event.
export async function settledTarget(page, name) {
  let point = await targetPoint(page, name);
  let stable = 0;
  for (let sample = 0; sample < 16; sample++) {
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    const next = await targetPoint(page, name);
    stable = Math.hypot(next.x - point.x, next.y - point.y) < 0.5 ? stable + 1 : 0;
    if (stable === 2) return next;
    point = next;
  }
  assert.fail(`${name} did not settle before input`);
}

export async function clickTarget(page, name) {
  const {x, y} = await targetPoint(page, name);
  await page.mouse.click(x, y);
  await new Promise(resolve => setTimeout(resolve, 350));
}

export async function openRadarPalettes(page) {
  const panel = '.rd-region[data-panel="Colors panel"]';
  await page.waitForSelector(".rd-palettes", { visible: true });
  await page.click(".rd-palettes");
  await page.waitForSelector(panel, { visible: true, timeout: 9000 });
  await waitForPalettePanel(page);
}

export async function waitForPalettePanel(page) {
  await waitForPanelTargets(page, '.rd-region[data-panel="Colors panel"]', [
    "Basemap", "Alert polygons", "Search radar palettes",
  ]);
}

// FlexLayout can move a panel before the canvas updates its hit targets.
export async function waitForPanelTargets(page, selector, labels) {
  await page.waitForFunction((selector, labels) => {
    const panel = document.querySelector(selector)?.getBoundingClientRect();
    const canvas = document.querySelector("#hookecho");
    const rect = canvas.getBoundingClientRect();
    return panel && labels.every((label) => {
      const t = globalThis.__hookechoUiTargets.controls[label]?.[0];
      if (!t) return false;
      const x = rect.x + (t.x + t.w / 2) * t.scale * rect.width / canvas.width;
      const y = rect.y + (t.y + t.h / 2) * t.scale * rect.height / canvas.height;
      return x >= panel.left && x <= panel.right && y >= panel.top && y <= panel.bottom;
    });
  }, { timeout: 9000 }, selector, labels);
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
}
