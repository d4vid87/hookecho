// Exercise the movable egui camera controls inside real FlexLayout map slots.
import assert from "node:assert/strict";
import puppeteer from "puppeteer";
import { installUiTargets, targetPoint, clickTarget } from "./fixtures/ui.mjs";
import { fixtureRadar } from "./fixtures/radar.mjs";

const base = process.env.HOOKECHO_BASE_URL ?? "http://127.0.0.1:4399/";
const scale = Number(process.env.HOOKECHO_DEVICE_SCALE ?? 1.25);
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_BIN,
  args: ["--no-sandbox", "--enable-unsafe-swiftshader", "--use-gl=angle", "--use-angle=swiftshader"],
});
const page = await browser.newPage();
const errors = [];
page.on("pageerror", (error) => errors.push(error.message));
const selector = "#radar-desktop [data-tool]";
try {
  await installUiTargets(page);
  await page.setBypassServiceWorker(true);
  await page.setViewport({ width: 1468, height: 950, deviceScaleFactor: scale });
  await page.evaluateOnNewDocument(() => {
    if (!localStorage.getItem("hookecho-settings"))
      localStorage.setItem(
        "hookecho-settings",
        JSON.stringify({
          setup_done: true,
          default_site: "KDMX",
          seeded_workspaces: true,
          radar_feed: "ArchiveOnly",
          mute_alerts: true,
        }),
      );
  });
  await fixtureRadar(page, { loopFrames: true, emptyOverlays: true, appOrigin: new URL(base).origin });
  await page.goto(base + "#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z", { waitUntil: "domcontentloaded" });
  await page.waitForSelector(selector);
  const wait = async (ms = 350) => new Promise((r) => setTimeout(r, ms));
  const shot = async (name) =>
    process.env.HOOKECHO_LAYOUT_OUTPUT &&
    page.screenshot({ path: process.env.HOOKECHO_LAYOUT_OUTPUT + "/" + name + ".png" });

  const area = async (selector) =>
    page.$eval(selector, (el) => {
      const { x, y, width: w, height: h } = el.getBoundingClientRect();
      return { x, y, w, h };
    });
  const dragFrom = async ({ x, y }, dx, dy, button) => {
    await page.mouse.move(x, y);
    await page.mouse.down({ button });
    // Deliver the drag across painted frames even with software WebGL.
    for (let i = 1; i <= 8; i++) {
      await page.mouse.move(x + dx * i / 8, y + dy * i / 8);
      await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => done())));
    }
    await page.mouse.up({ button });
    await wait();
  };
  const slide = async (selector, dx, dy, button = "left") => {
    const b = await area(selector);
    await dragFrom({ x: b.x + b.w / 2, y: b.y + b.h / 2 }, dx, dy, button);
  };
  const grip = ".rd-camera-grip";
  const split = '.rd-region[data-panel="3D controls"]';
  const scene = () => JSON.parse(Buffer.from(new URL(page.url()).hash.slice(7), "base64url"));
  await page.waitForFunction(() => location.hash.startsWith("#scene="));
  await targetPoint(page, "Radar color scale");
  await wait(800);
  const replay = scene();
  // Use real secondary-button events and the saved scene, so a CSS-only
  // transform or a drag falling through to pan cannot pass this check.
  await page.goto(base + "?dock=station#scene=" + Buffer.from(JSON.stringify(replay)).toString("base64url"), {
    waitUntil: "domcontentloaded",
  });
  const flat = ".rd-projection button:first-child";
  const compass = '.rd-map-nav [aria-label="Face north"]';
  await page.waitForSelector(flat, { visible: true });
  await wait(800);
  const pane = () => scene().workspace.panes[0];
  // The address bar updates at most once every 750 ms, independently of paint.
  const waitForCamera = async (matches) => {
    const deadline = Date.now() + 5000;
    while (!matches(pane())) {
      assert.ok(Date.now() < deadline, "Timed out waiting for the map scene");
      await wait(100);
    }
  };
  await waitForCamera(() => !!scene().radar_sources?.[0]);
  const archive = scene().radar_sources;
  const initialZoom = pane().zoom;
  // Cover focus on both the canvas and a React control.
  // Page keys must not scroll the page or change the selected tilt.
  for (const [key, delta, target] of [
    ["PageUp", 1, '.rd-map-nav button[aria-keyshortcuts="Z PageUp"]'],
    ["PageDown", -1, "#hookecho"],
  ]) {
    const before = pane();
    await page.focus(target);
    await page.keyboard.press(key);
    // The URL can capture an intermediate animation frame. Wait for each
    // endpoint before reversing direction or testing exact rotation invariants.
    const targetZoom = initialZoom + (delta > 0 ? delta : 0);
    await waitForCamera((p) => Math.abs(p.zoom - targetZoom) < 1e-9);
    assert.equal(pane().tilt, before.tilt);
    assert.equal(await page.evaluate(() => document.activeElement.id), "hookecho");
    assert.equal(await page.evaluate(() => window.scrollY), 0);
  }
  assert.deepEqual(scene().radar_sources, archive);
  console.log("Page Up and Page Down zoom kept the selected tilt and replay");
  const start = pane();
  const expectTurn = async (turned) => {
    await page.waitForSelector(compass, { visible: turned, hidden: !turned, timeout: 5000 });
    await waitForCamera((p) => (p.bearing_deg !== 0) === turned);
    const current = pane();
    for (const key of ["lon", "lat", "zoom", "pitch_deg", "site", "moment"]) assert.equal(current[key], start[key], key);
    assert.equal(await page.$eval(grip, (el) => el.hidden), true);
  };
  // Check the real canvas event after the viewer's handlers have run.
  await page.$eval("#hookecho", (canvas) => {
    canvas.addEventListener("contextmenu", (event) => {
      canvas.dataset.menuPrevented = String(event.defaultPrevented);
    }, { once: true });
  });
  const radar = await area(".rd-map");
  await page.mouse.click(radar.x + radar.w / 2, radar.y + radar.h / 2, { button: "right" });
  await page.waitForSelector('#hookecho[data-menu-prevented="true"]', { timeout: 3000 });
  await wait(800);
  await expectTurn(false);
  await slide(".rd-map", 110, -50, "right");
  await expectTurn(true);
  assert.ok(pane().bearing_deg > 0 && pane().bearing_deg < 90);
  // Reopen the saved view. The compass must follow the camera even when
  // the current session hasn't received any mouse input.
  await wait(800);
  const saved = scene();
  assert.deepEqual(saved.radar_sources, archive);
  // A reload resumes live data. Wait for the new scene before comparing bearings.
  await page.reload({ waitUntil: "domcontentloaded" });
  await waitForCamera(() => scene().time_mode === "live");
  await expectTurn(true);
  assert.equal(pane().bearing_deg, saved.workspace.panes[0].bearing_deg);
  await page.click(compass);
  await expectTurn(false);
  await slide(".rd-map", -110, 45, "right");
  await expectTurn(true);
  assert.ok(pane().bearing_deg > 270 && pane().bearing_deg < 360);
  await page.click(flat);
  await expectTurn(false);
  await slide(".rd-map", 0, 70, "right");
  await wait(800);
  await expectTurn(false);
  await slide(".rd-map", 100, 0);
  await waitForCamera((p) => p.lon < start.lon);
  assert.equal(pane().bearing_deg, 0);
  console.log("Right-click, 2D rotation, reload, north reset and left-button pan passed");

  // Turn via the second pane in Compare and reset both from the common 2D control.
  await page.click(".rd-templates");
  await page.waitForSelector(".rt-dialog[open]");
  await page.click('[data-template="compare"]');
  await page.waitForSelector("#flexlayout-tabbutton-dock-Compare", { visible: true });
  await page.click("#flexlayout-tabbutton-dock-Compare");
  await page.waitForSelector('[data-control="2D"] button', { visible: true });
  await waitForCamera(() => scene().workspace.panes.length === 2);
  const beforeZoom = scene().workspace;
  assert.ok(beforeZoom.link_cameras);
  await page.focus("#hookecho");
  for (const [key, offset] of [["PageUp", 1], ["PageDown", 0]]) {
    await page.keyboard.press(key);
    // As in single-pane mode, wait for both endpoints before measuring rotation.
    await waitForCamera(() => scene().workspace.panes.every((p, i) =>
      Math.abs(p.zoom - beforeZoom.panes[i].zoom - offset) < 1e-9));
  }
  const linked = scene().workspace;
  await dragFrom(await targetPoint(page, "Analysis map 2"), 110, 42, "right");
  await waitForCamera((p) => p.bearing_deg > 0 && p.bearing_deg === scene().workspace.panes[1].bearing_deg);
  for (const [i, current] of scene().workspace.panes.entries()) {
    for (const key of ["lon", "lat", "zoom", "pitch_deg", "site", "moment"]) {
      assert.equal(current[key], linked.panes[i][key], key);
    }
  }
  await page.click('[data-control="2D"] button');
  await waitForCamera(() => scene().workspace.panes.every((p) => p.bearing_deg === 0));
  console.log("Linked Compare rotation and reset passed");

  replay.workspace.panes[0].pitch_deg = 45;
  const hash = "#scene=" + Buffer.from(JSON.stringify(replay)).toString("base64url");
  const ready = () => page.waitForSelector(grip, { visible: true, timeout: 12000 });
  // A newly opened canvas area reports its measuring pass before its final
  // transform. Wait for the named button and grip to share the painted row.
  const aligned = async (name, previousX) => {
    await page.waitForFunction(
      (name, previousX) => {
        const rect = document.querySelector(".rd-camera-grip")?.getBoundingClientRect();
        if (!rect?.height) return false;
        if (previousX != null && rect.x === previousX) return false;
        const canvas = document.querySelector("#hookecho");
        const t = globalThis.__hookechoUiTargets.controls[name]?.[0];
        if (!t) return false;
        const r = canvas.getBoundingClientRect();
        const x = r.x + ((t.x + t.w / 2) * t.scale * r.width) / canvas.width;
        const y = r.y + ((t.y + t.h / 2) * t.scale * r.height) / canvas.height;
        // When a side panel closes, the grip moves horizontally before the
        // next hit-test pass. Both rows can have exactly the same height.
        const map = document.querySelector(".rd-map")?.getBoundingClientRect();
        if (!map || x <= rect.right || x >= Math.min(map.right, innerWidth)) return false;
        return name === "Expand 3D controls"
          ? Math.abs(y - rect.y - rect.height / 2) < 3
          : y >= rect.y && y <= rect.bottom + 6;
      },
      { timeout: 9000 },
      name,
      previousX,
    );
  };
  const tap = async (name) => {
    await aligned(name);
    await clickTarget(page, name);
  };
  // FlexLayout restores a model before the paused canvas paints its new bounds.
  // Wait for the actual position, even when the previous frame is still aligned.
  const atPosition = async (expected) => {
    await page.waitForFunction(
      ({ x, y }) => {
        const r = document.querySelector(".rd-camera-grip")?.getBoundingClientRect();
        return r && r.x === x && r.y === y;
      },
      { timeout: 9000 },
      expected,
    );
    assert.deepEqual(await check(), expected);
  };
  const open = async (id) => {
    await page.click(".rd-templates");
    await page.waitForSelector(".rt-dialog[open]");
    await page.click('[data-template="' + id + '"]');
    await page.waitForSelector('[data-mode="use"][data-template-id="' + id + '"]');
    await ready();
    await wait();
  };
  const check = async () => {
    await aligned("Expand 3D controls");
    assert.equal(await page.$(split), null);
    const map = await area(".rd-map");
    const g = await area(grip);
    const camera = await targetPoint(page, "Expand 3D controls");
    assert.ok(g.w >= 28 && g.h > 24 && g.h <= 52);
    assert.ok(g.x >= map.x && g.y >= map.y && g.y + g.h <= map.y + map.h);
    assert.ok(camera.x > g.x + g.w && camera.x < Math.min(map.x + map.w, page.viewport().width));
    assert.ok(Math.abs(camera.y - g.y - g.h / 2) < 3, "Grip and camera must stay aligned");
    assert.ok(
      await page.$eval(grip, (e) => {
        const r = e.getBoundingClientRect();
        return e.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
      }),
    );
    return g;
  };

  // Match a returning user who opened a 3D scene in Panorama before this change.
  await page.evaluate(() =>
    localStorage.setItem(
      "hookecho-template-v1:wide::panel:3D controls",
      JSON.stringify({ side: "right", weight: 37 }),
    ),
  );
  await page.goto(base + "?dock=wide" + hash, { waitUntil: "domcontentloaded" });
  await ready();
  await targetPoint(page, "Archive storm volume");
  await wait(700);
  const first = await check();
  const map = await area(".rd-map");
  await shot("panorama-3d");
  const before = scene().workspace.panes[0];
  await slide(grip, -187, -114);
  const moved = await check();
  assert.ok(Math.abs(moved.x - first.x + 187) < 2 && Math.abs(moved.y - first.y + 114) < 2);
  const after = scene().workspace.panes[0];
  for (const key of ["lon", "lat", "pitch_deg", "bearing_deg", "zoom"]) assert.equal(after[key], before[key]);
  await tap("Expand 3D controls");
  await targetPoint(page, "Map tilt");
  assert.deepEqual(await area(".rd-map"), map);
  await tap("Collapse 3D controls");
  await tap("Storm profile");
  await targetPoint(page, "Storm profile at map center");
  assert.deepEqual(await area(".rd-map"), map);
  await tap("Back to 3D controls");
  await tap("Archive storm volume");
  const volume = await (await page.waitForSelector("#storm-volume iframe", { timeout: 7000 })).contentFrame();
  await volume.waitForSelector("#back", { visible: true });
  const canvas = await volume.waitForSelector('#volumeWorkspace [data-window="stage"] #scene[data-basemap="obsidian"]');
  await volume.click("#split");
  const separator = '#storm-volume [role="separator"]';
  await page.waitForSelector(separator, { visible: true });
  const alignedSplit = () => page.waitForFunction(() => {
    const edge = document.querySelector("#storm-volume").getBoundingClientRect().left;
    const { right, width } = document.querySelector(".rd-map").getBoundingClientRect();
    return width > 0 && right <= edge && document.querySelector(".rd-workspace").getBoundingClientRect().right === edge;
  });
  await alignedSplit();
  const beforeResize = await area("#storm-volume");
  await page.focus(separator);
  await page.keyboard.press("ArrowLeft");
  await alignedSplit();
  assert.equal((await area("#storm-volume")).w, beforeResize.w + 32);
  // The dock and its open volume should switch maps in place, even during replay.
  for (const [theme, slug] of [["Porcelain", "frost"], ["Midnight", "obsidian"]]) {
    await page.click(".rd-theme");
    await page.waitForSelector(".rr-theme-picker[open]");
    await page.locator(`.rr-samples button ::-p-text(${theme})`).click();
    await volume.waitForFunction((el, expected) => el.dataset.basemap === expected, {}, canvas, slug);
    if (theme === "Porcelain") {
      // Reset applies only to the Storm volume panels, even in a narrow split.
      if (await volume.$eval("#more", (el) => el.offsetWidth > 0)) await volume.click("#more");
      await volume.click("#editVolume");
      await volume.click("#volumeDefault");
      await volume.click("#volumeDone");
      await volume.waitForSelector("#stage .zoom", { visible: true });
      await alignedSplit();
      assert(await canvas.evaluate((el) => el === document.querySelector("#scene") && el.dataset.basemap === "frost"));
    }
  }
  await volume.click("#back");
  await page.waitForSelector("#storm-volume", { hidden: true });
  await page.waitForFunction(() => document.querySelector(".rd-workspace").clientWidth === innerWidth);
  await atPosition(moved);
  await page.click(".rd-edit");
  await page.waitForSelector(".rd-cancel");
  // The inspector reduces the map width. Don't measure the previous row
  // while the desktop layout is still resizing the canvas.
  await aligned("Expand 3D controls", moved.x);
  const draft = await check();
  await slide(grip, 96, 45);
  const edited = await check();
  assert.ok(edited.x > draft.x + 90);
  await page.click('[title="Undo layout change"]');
  await atPosition(draft);
  await page.click('[title="Redo layout change"]');
  await atPosition(edited);
  await page.click(".rd-cancel");
  await atPosition(moved);
  await page.evaluate((hash) => history.replaceState(null, "", location.search + hash), hash);
  await page.reload();
  await ready();
  await wait(750);
  assert.deepEqual(await check(), moved);
  await page.setViewport({ width: 393, height: 852, deviceScaleFactor: scale });
  await wait(650);
  await check();
  assert.ok((await area(".rd-map")).w <= 393);
  await page.setViewport({ width: 1468, height: 950, deviceScaleFactor: scale });
  await wait(650);
  assert.deepEqual(await check(), moved);
  console.log("Drag, volume, profile, camera, undo, redo, cancel and reload passed");
  for (const id of [
    "focus",
    "station",
    "watch",
    "replay",
    "field",
    "layers",
    "volume",
    "forecast",
    "wide",
    "compare",
  ]) {
    await open(id);
    const initial = await check();
    if (id === "wide") assert.deepEqual(initial, moved);
    const box = await area(".rd-map");
    await page.focus(grip);
    // An aligned canvas can still be the old frame on a busy renderer.
    const waitForY = (expected) => page.waitForFunction(
      (grip, y) => Math.abs(document.querySelector(grip)?.getBoundingClientRect().y - y) < 2,
      { timeout: 9000 }, grip, expected,
    );
    await page.keyboard.press("ArrowUp");
    await waitForY(initial.y - 8);
    const movedY = (await check()).y;
    assert.ok(Math.abs(movedY - initial.y + 8) < 2, id + ": " + initial.y + " → " + movedY);
    assert.equal(await page.$eval(grip, (el) => el === document.activeElement), true, id + " lost grip focus");
    await page.keyboard.press("Home");
    // Panorama has a saved, non-default starting position.
    if (id !== "wide") await waitForY(initial.y);
    else await wait();
    assert.deepEqual(await area(".rd-map"), box);
    await check();
    console.log(id, "3D toolbar passed");
  }
  // The expanded panel remains dockable. Collapsing it must always return
  // the full map width, including when FlexLayout has a saved side and weight.
  await page.click(".rd-edit");
  await page.click(".rd-inspector nav button:last-child");
  await page.locator(".rd-manage button ::-p-text(Dock panel)").click();
  await page.click(".rd-finish");
  await wait();
  const pair = await area(".rd-map");
  const compact = await check();
  const closeDock = async () => {
    await page.waitForSelector(split, { visible: true });
    await page.waitForSelector(grip, { hidden: true });
    await page.waitForFunction((split) => {
      const t = globalThis.__hookechoUiTargets.controls["Collapse 3D controls"]?.[0];
      const canvas = document.querySelector("#hookecho");
      const panel = document.querySelector(split)?.getBoundingClientRect();
      if (!t || !panel) return false;
      const r = canvas.getBoundingClientRect();
      const x = r.x + ((t.x + t.w / 2) * t.scale * r.width) / canvas.width;
      return x > panel.left && x < panel.right;
    }, { timeout: 9000 }, split);
    await clickTarget(page, "Collapse 3D controls");
    await page.waitForSelector(split, { hidden: true });
    await atPosition(compact);
    assert.deepEqual(await area(".rd-map"), pair);
  };
  await tap("Expand 3D controls");
  await closeDock();
  // Maximizing hides all dock slots. Camera controls must remain movable
  // here, and restoring panels should honor the user's docking preference.
  await page.click('[title="Expand radar"]');
  await page.waitForSelector('[title="Show panels"]');
  await wait();
  const full = await area(".rd-map");
  assert.ok(full.h > pair.h);
  await tap("Expand 3D controls");
  await targetPoint(page, "Map tilt");
  await aligned("Collapse 3D controls");
  assert.equal(await page.$(split), null);
  assert.deepEqual(await area(".rd-map"), full);
  await page.click('[title="Show panels"]');
  await closeDock();
  console.log("Optional docking and maximized radar passed");

  // Enter through the phone profile with touch input, not just a narrow desktop window.
  await page.setViewport({ width: 393, height: 852, isMobile: true, hasTouch: true, deviceScaleFactor: 2 });
  await page.goto(base + "?dock=wide" + hash, { waitUntil: "domcontentloaded" });
  await ready();
  await targetPoint(page, "Archive storm volume");
  const phone = await check();
  const phoneMap = await area(".rd-map");
  const x = phone.x + phone.w / 2;
  const y = phone.y + phone.h / 2;
  const finger = await page.touchscreen.touchStart(x, y);
  for (let i = 1; i <= 6; i++) await finger.move(x, y - i * 20);
  await finger.end();
  await wait();
  const dragged = await check();
  assert.ok(Math.abs(dragged.y - phone.y + 120) < 2, "Touch should move the toolbar with the finger");
  assert.deepEqual(await area(".rd-map"), phoneMap);
  const angle = await targetPoint(page, "Expand 3D controls");
  await page.touchscreen.tap(angle.x, angle.y);
  await targetPoint(page, "Map tilt");
  await aligned("Collapse 3D controls");
  const close = await targetPoint(page, "Collapse 3D controls");
  await page.touchscreen.tap(close.x, close.y);
  await aligned("Expand 3D controls");
  assert.deepEqual(await check(), dragged);
  console.log("Touch drag and camera controls passed");
  assert.deepEqual(errors, []);
} catch (error) {
  console.error(error, errors);
  if (process.env.HOOKECHO_LAYOUT_OUTPUT)
    await page.screenshot({ path: process.env.HOOKECHO_LAYOUT_OUTPUT + "/failed.png" });
  throw error;
} finally {
  await browser.close();
}
