// Real browser gestures against the desktop workbench and the same saved radar profile.
import assert from "node:assert/strict";
import puppeteer from "puppeteer";
import { installUiTargets, targetPoint, waitForPanelTargets } from "./fixtures/ui.mjs";
import { fixtureRadar } from "./fixtures/radar.mjs";

const base = process.env.HOOKECHO_BASE_URL ?? "http://127.0.0.1:4399/";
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
  await page.setViewport({ width: 1468, height: 950, deviceScaleFactor: 1.25 });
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
  const part = (id) => '[data-part="' + id + '"]';
  const area = async (selector) =>
    page.$eval(selector, (el) => {
      const { x, y, width: w, height: h } = el.getBoundingClientRect();
      return { x, y, w, h };
    });
  const slide = async (selector, dx, dy, offsetY) => {
    const b = await area(selector);
    const x = b.x + b.w / 2,
      y = b.y + (offsetY ?? b.h / 2);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx, y + dy, { steps: 8 });
    await page.mouse.up();
    await wait();
  };
  await page.waitForSelector(".rr-logo");
  await targetPoint(page, "Radar color scale");
  await wait(800);
  // The precision gesture still works for existing full-map overlays.
  const precision = async (name = "Logo", dx = 0, dy = 0) => {
    await page.keyboard.down("Alt");
    await page.waitForSelector(part(name));
    if (dx || dy) await slide(part(name), dx, dy);
    else await page.click(part(name));
    await page.keyboard.up("Alt");
    await page.waitForSelector(".rr-inspector");
  };
  await precision();
  await page.waitForSelector(".rr-inspector");
  await shot("editing");
  await page.click(part("Layers"));
  const original = await area(part("Layers"));
  await slide("[data-corner=e]", 35, 0);
  const wider = await area(part("Layers"));
  assert.ok(wider.w > original.w + 20 && Math.abs(wider.h - original.h) < 1);
  await slide("[data-corner=se]", -100, -60);
  const smaller = await area(part("Layers"));
  assert.ok(smaller.h >= original.h * 0.65 - 1, "Corner resize must respect the shorter axis");
  assert.ok(Math.abs(smaller.w / smaller.h - wider.w / wider.h) < 0.03);
  await page.click('[aria-label="Undo"]');
  await wait();
  await page.click('[title="Lock position"]');
  await slide(part("Layers"), 100, 100);
  assert.deepEqual(await area(part("Layers")), wider);
  await page.click('[title="Unlock"]');
  await page.click('[title="Dock bottom"]');
  await page.click('[title="Duplicate shortcut"]');
  await page.waitForSelector(part("Layers · copy"), { timeout: 3000 });
  const copy = await area(part("Layers · copy"));
  assert.ok(copy.y + copy.h < (await area(part("Layers"))).y, "The copy should clear the original");
  await page.click('[title="Dock right"]');
  assert.ok((await area(part("Layers · copy"))).x > 1200);
  await page.click('[title="Make collapsible after Done"]');
  await page.select('[aria-label="Selected control"]', "Layers");
  await page.click('[title="Hide control"]');
  await page.click(".rr-done");
  await wait();
  assert.equal(await page.$eval(selector, (el) => getComputedStyle(el).visibility), "hidden");
  await page.click(".rr-drawer");
  await page.waitForSelector('.rr-drawer[aria-expanded="false"]', { timeout: 3000 });
  await page.click(".rr-drawer");
  await precision();
  await page.waitForSelector(".rr-inspector", { timeout: 3000 });
  await page.click('[title^="Restore all"]');
  await page.click(".rr-done");
  await wait();
  assert.equal(await page.$(".rr-drawer"), null);
  await precision("Logo", 125, 193);
  await page.waitForSelector(".rr-dock", { timeout: 3000 });

  assert.ok((await area(part("Logo"))).y > 180);
  await slide("[data-corner=se]", 90, 38);
  assert.ok((await area(part("Logo"))).w > 200);
  await slide(part("Station"), 110, 310);
  await slide(part("Playback"), -200, -272);
  await slide(part("Zoom & pin"), -140, 125);
  await slide(part("Color scale"), -152, 23);
  await slide(part("Radar"), 460, 160);
  await slide(part("Layers"), 105, 221);
  await wait();
  await shot("arranged");
  await page.click('[title^="Move individual"]');
  await page.waitForSelector(part("Zoom in"));
  await page.waitForSelector(part("2D"));
  await slide(part("Product"), 440, 65);
  const product = await area(part("Product"));
  await page.click("[aria-label=Undo]");
  assert.ok((await area(part("Product"))).x < 200);
  await page.click("[aria-label=Redo]");
  await wait();
  await shot("separate");
  await page.click(".rr-done");
  await wait();
  await shot("saved");
  const settings = await page.evaluate(() => localStorage.getItem("hookecho-arrange-v1:"));
  assert.ok(settings);
  await page.mouse.click(product.x + product.w / 2, product.y + product.h / 2);
  await wait(600);
  await shot("product");
  await targetPoint(page, "Show velocity");
  await page.keyboard.press("Escape");
  await wait();
  // A malformed sibling entry must not prevent recovery of the saved layout.
  await page.evaluate((saved) => {
    localStorage.setItem("hookecho-arrange-v1:", JSON.stringify({ broken: null, ...JSON.parse(saved) }));
    history.replaceState(null, "", "#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z");
  }, settings);
  await page.reload({ waitUntil: "domcontentloaded" });
  await page.waitForSelector(".rr-logo");
  await wait(1000);
  await shot("reload");
  assert.ok((await area(".rr-logo")).w > 200);
  await precision();
  await wait();
  await page.click('[title^="Restore all"]');
  await wait();
  await page.keyboard.press("Escape");
  await wait();
  assert.ok((await area(".rr-logo")).w > 200);
  await precision();
  await wait();
  await page.click('[title^="Restore all"]');
  await wait();
  await page.click(".rr-done");
  await wait();
  assert.equal(await page.evaluate(() => localStorage.getItem("hookecho-arrange-v1:")), null);
  await page.keyboard.down("Alt");
  await page.waitForSelector(part("Station"));
  await slide(part("Station"), 115, 230);
  await page.keyboard.up("Alt");
  await page.waitForSelector(".rr-dock", { timeout: 3000 });
  assert.ok((await area(part("Station"))).y > 260);
  await page.keyboard.press("Escape");
  await wait();
  await precision("Layers", 120, 212);
  await page.waitForSelector(".rr-dock", { timeout: 3000 });
  const shortcut = '[data-tool="0"]';
  assert.ok((await area(part("Layers"))).y > 220);
  await page.click(".rr-done");
  await page.waitForFunction(selector => document.querySelector(selector)?.getBoundingClientRect().y > 220,
    {timeout: 5000}, shortcut);
  const movedShortcut = await area(shortcut);
  await page.click(shortcut);
  await targetPoint(page, "Close Layers");
  await precision();
  const panel = part("Layers panel");
  // Drag by the panel header, clear of the floating editor and its resize handles.
  await page.waitForFunction(selector => {
    const el = document.querySelector(selector);
    if (!el) return false;
    const {x, y, width} = el.getBoundingClientRect();
    return el.contains(document.elementFromPoint(x + width / 2, y + 24));
  }, {timeout: 5000}, panel);
  const layers = await area(panel);
  await slide(panel, layers.x > 670 ? -370 : 370, 0, 24);
  const moved = await area(panel);
  assert.ok(Math.abs(moved.x - layers.x) > 300, `Layers moved from ${layers.x} to ${moved.x}`);
  await page.keyboard.press("-");
  await wait();
  assert.ok((await area(part("Layers panel"))).w < moved.w);
  await shot("panel");
  await page.click(".rr-done");
  await page.waitForSelector(".rr-start");
  await page.click(".rr-start");
  await page.waitForSelector('[data-template-id="flex"][data-mode="edit"] [data-product]', {
    timeout: 10000,
  });
  // The actual egui layer moves with its FlexLayout divider, including its close target.
  const pane = ".rd-layout";
  await page.waitForSelector(pane + " .rd-region", { visible: true, timeout: 6000 });
  await wait(600);
  await shot("canvas-tab");
  const initialRegion = await area(pane + " .rd-region");
  const divider = pane + " .flexlayout__row > .flexlayout__splitter_horz";
  await slide(divider, -90, 0);
  const resized = await area(pane + " .rd-region");
  assert.ok(resized.w > initialRegion.w + 50);
  const handle = pane + " .flexlayout__tabset:has([aria-label=\"Move Layers panel\"]) .flexlayout__tab_button";
  const start = await area(handle);
  const map = await area("#hookecho");
  await slide(handle, map.x + 12 - start.x - start.w / 2, map.y + map.h / 2 - start.y - start.h / 2);
  const movedPanel = await area(pane + " .rd-region");
  assert.ok(movedPanel.x < map.x + 20, "drag panel tab across the map");
  await waitForPanelTargets(page, pane + ' .rd-region[data-panel="Layers panel"]', ["Close Layers"]);
  const close = await targetPoint(page, "Close Layers");
  assert.ok(close.x < movedPanel.x + movedPanel.w && close.x > movedPanel.x);
  await page.mouse.click(close.x, close.y);
  await page.waitForSelector(pane + " .rd-region", { hidden: true, timeout: 3000 });
  await page.locator(".flexlayout__border_button ::-p-text(Layers)").click();
  await page.locator('.rd-content [data-control="Layers"] button').click();
  await page.waitForSelector(pane + " .rd-region", { visible: true, timeout: 5000 });
  await wait(500);
  await page.locator(".flexlayout__border_button ::-p-text(Layers)").click();
  await wait(500);
  const reopened = await area(pane + " .rd-region");
  assert.ok(
    Math.abs(reopened.x - movedPanel.x) < 3 && Math.abs(reopened.w - movedPanel.w) < 4,
    "remember panel split",
  );
  await page.click(".rd-done");
  await page.click(".rd-templates");
  await page.click(".rt-full-map");
  await page.waitForSelector(".rr-start");
  // The full map mounts before the saved transforms are applied to its shortcuts.
  await page.waitForFunction((selector, expected) => {
    const rect = document.querySelector(selector)?.getBoundingClientRect();
    return rect && Math.abs(rect.x - expected.x) < 5 && Math.abs(rect.y - expected.y) < 5;
  }, {timeout: 5000}, shortcut, movedShortcut);
  assert.deepEqual(errors, []);
  console.log("Direct manipulation passed");
} catch (error) {
  console.error(errors);
  if (process.env.HOOKECHO_LAYOUT_OUTPUT)
    await page
      .screenshot({ path: process.env.HOOKECHO_LAYOUT_OUTPUT + "/arrange-failure.png" })
      .catch(() => {});
  throw error;
} finally {
  await browser.close();
}
