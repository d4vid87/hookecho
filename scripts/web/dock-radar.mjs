// Real browser gestures against the desktop workbench and the same saved radar profile.
import assert from "node:assert/strict";
import puppeteer from "puppeteer";
import { installUiTargets, targetPoint } from "./fixtures/ui.mjs";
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

  const area = async (selector) =>
    page.$eval(selector, (el) => {
      const { x, y, width: w, height: h } = el.getBoundingClientRect();
      return { x, y, w, h };
    });
  const slide = async (selector, dx, dy) => {
    const b = await area(selector);
    const x = b.x + b.w / 2,
      y = b.y + b.h / 2;
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx, y + dy, { steps: 8 });
    await page.mouse.up();
    await wait();
  };
  await page.waitForSelector(".rr-logo");
  await targetPoint(page, "Radar color scale");
  await wait(800);
  const open = async () => {
    await page.click(".rr-bar [aria-haspopup]");
    await page.waitForSelector('[data-target="Dock panels"]');
    await page.click('[data-target="Dock panels"]');
    await page.waitForSelector(".rd-layout [data-product]", { timeout: 6000 });
    await wait(800);
  };
  const fullMap = async () => {
    await page.click(".rd-done");
    await page.click(".rd-templates");
    await page.click(".rt-full-map");
    await page.waitForSelector(".rr-logo");
  };
  const tab = (name) => "#flexlayout-tabbutton-dock-" + name;
  const splitter = ".flexlayout__row > .flexlayout__splitter_horz";
  const activate = async (name) => {
    await page.click(tab(name));
    await wait();
  };
  const drag = async (from, to) => {
    const r = await area(tab(from));
    await slide(tab(from), to.x - r.x - r.w / 2, to.y - r.y - r.h / 2);
    await wait(400);
  };
  const map = () => area("#hookecho");
  const undo = () => page.click('[title="Undo layout change"]');
  const redo = () => page.click('[title="Redo layout change"]');
  const full = await map();
  const chunks = () =>
    page.evaluate(
      () => performance.getEntriesByType("resource").filter((e) => e.name.includes("/radar-chunk-")).length,
    );
  const before = await chunks();
  assert.equal(await page.$(".rd-layout"), null, "Existing full map users should keep Inset");
  await open();
  assert.ok((await chunks()) > before);
  for (const panel of ["Views", "Station", "Products", "Scale", "Tools", "Playback"])
    assert.ok(await page.$(tab(panel)), panel);
  await shot("dock");
  const initial = await map();
  assert.ok(initial.w < full.w);
  assert.equal(await page.$(".rr-bar,.rr-views,.rr-logo,.rr-arrange"), null);
  // Empty canvas frames emit no named controls. Clear the last full-map frame before requesting a fresh pass.
  await page.evaluate(() => {
    globalThis.__hookechoUiTargets.controls = {};
    globalThis.dispatchEvent(new Event("resize"));
  });
  await wait(500);
  const native = await page.evaluate(() => Object.keys(globalThis.__hookechoUiTargets.controls));
  for (const label of [
    "Radar color scale",
    "Choose radar station",
    "Play radar loop",
    "Pause radar loop",
    "Local radar",
    "Zoom in",
  ])
    assert.ok(!native.includes(label), label);
  assert.ok(await page.$(".rd-scale canvas"));
  const detach = async (key) => {
    const sel = '[data-control="' + key + '"]';
    const r = await area(sel);
    await slide(sel, 22 - r.x - r.w / 2, initial.y + initial.h / 2 - r.y - r.h / 2);
    await wait(500);
    await shot("dock-detach");
    await page.waitForSelector(tab(key), { timeout: 4000 });
    assert.equal((await page.$$(sel)).length, 1);
    assert.ok((await map()).x > 100);
  };
  await detach("VEL");
  await page.evaluate(() =>
    history.replaceState(null, "", location.search + "#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z"),
  );
  assert.ok((await map()).x < 240);
  await page.click(".rd-finish");
  await page.reload({ waitUntil: "domcontentloaded" });
  await page.waitForSelector('.rd-single [data-product="VEL"]', { timeout: 15000 });
  assert.equal(await page.$('.rd-products:not(.rd-single) [data-product="VEL"]'), null);
  await wait(850);
  await page.waitForSelector('.rd-transport button[title="Previous scan"]:enabled', { timeout: 12000 });
  await page.click('[data-product="VEL"]');
  await page.waitForSelector('[data-product="VEL"][aria-pressed="true"]', { timeout: 4500 });
  await page.click(".rd-edit");
  await page.click(tab("VEL") + " .flexlayout__tab_button_trailing");
  await wait();
  assert.equal(await page.$(tab("VEL")), null);
  assert.ok(await page.$('.rd-products:not(.rd-single) [data-product="VEL"]'));
  await page.click('[data-product="REF"]');
  await wait();
  await page.click('[data-product="VEL"]');
  await page.waitForSelector('[data-product="VEL"][aria-pressed="true"]', { timeout: 4500 });
  await page.waitForSelector('.rd-transport button[title="Previous scan"]:enabled');
  await page.click('.rd-transport button[title="Previous scan"]');
  await wait();
  await page.click('.rd-transport button[title="Play loop"]');
  await page.waitForSelector('.rd-transport button[title="Pause loop"]', { timeout: 4500 });
  await page.click('.rd-transport button[title="Pause loop"]');
  await page.waitForSelector('.rd-transport button[title="Play loop"]', { timeout: 4500 });
  await page.click('[data-product="REF"]');
  await slide(splitter, -74, 0);
  const changed = await map();

  assert.ok(changed.w < initial.w - 50);
  await undo();
  await wait();
  assert.ok(Math.abs((await map()).w - initial.w) < 3);
  await redo();
  await wait();
  assert.ok(Math.abs((await map()).w - changed.w) < 3);
  await drag("Views", { x: 24, y: initial.h / 2 });
  const split = await map();

  await shot("dock-split");
  assert.ok(split.x > 100);
  const target = await area(tab("Tools"));
  await drag("Views", { x: target.x + target.w / 2, y: target.y + target.h / 2 });
  await wait(600);
  await shot("dock-group");

  assert.ok((await map()).x < 2);
  await activate("Tools");
  const grouped = await map();
  await page.select('[aria-label="Move Tools"]', "bottom");
  await wait();
  assert.ok((await map()).h < initial.h - 50);
  await wait(700);
  await shot("dock-bottom");
  assert.equal(await page.evaluate(() => document.elementFromPoint(250, 220)?.id), "hookecho");
  await undo();
  await wait();
  assert.equal((await map()).h, grouped.h);
  await page.click(".rd-inspector nav button:last-child");
  await page.click('[title="Stack panels on left"]');
  await wait(600);
  const left = await map();
  assert.ok(left.x > 190);
  await undo();
  await wait();
  assert.deepEqual(await map(), grouped, "Undo should restore the custom split");
  assert.ok(
    await page.$eval(
      tab("Views"),
      (el) => !!el.closest('[role="tablist"]')?.querySelector("#flexlayout-tabbutton-dock-Tools"),
    ),
  );
  await redo();
  await wait();
  assert.deepEqual(await map(), left);
  await page.click('[data-control="Dual"] button');
  await page.waitForSelector('[data-control="Dual"] [aria-pressed="true"]', { timeout: 5000 });
  await page.click('[data-control="Radar"] button');
  await page.waitForSelector('[data-control="Radar"] [aria-pressed="true"]', { timeout: 5000 });
  await page.click('[data-control="Warnings"] button');
  await page.waitForSelector('[data-control="Warnings"] [aria-pressed="true"]', { timeout: 5000 });
  await page.click('[data-control="Warnings"] button');
  await page.waitForSelector('[data-control="Warnings"] [aria-pressed="false"]', { timeout: 5000 });
  await page.click('[data-control="Replay"] button');
  await page.waitForSelector('[data-control="Replay"] [aria-pressed="true"]', { timeout: 4000 });
  await page.keyboard.press("Escape");
  await page.waitForSelector('[data-control="Replay"] [aria-pressed="false"]', { timeout: 4000 });
  await page.click(".rd-finish");
  await page.click(".rd-templates");
  await page.locator(".rt-footer ::-p-text(Radar controls)").click();
  await page.waitForSelector('[data-target="Dock panels"]');
  await page.keyboard.press("Escape");
  await wait();
  await page.click(".rd-templates");
  await page.click(".rt-full-map");
  await wait();
  assert.deepEqual(await map(), full);
  await page.evaluate(() => history.replaceState(null, "", "#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z"));
  await page.reload({ waitUntil: "domcontentloaded" });
  await page.waitForSelector(".rr-logo");
  assert.equal(await page.$(".rd-layout"), null);
  await open();
  assert.deepEqual(await map(), left);
  await page.click(".rd-inspector nav button:last-child");
  await page.click('[title="Stack panels on right"]');
  await wait(600);
  assert.deepEqual(await map(), initial);
  // A preset is a single undoable edit, even on a freshly reopened dock.
  assert.ok(await page.$('[title="Undo layout change"]:enabled'), "Preset lost the previous arrangement");
  await undo();
  await wait();
  assert.deepEqual(await map(), left);
  await redo();
  await wait();
  assert.deepEqual(await map(), initial);
  await page.setViewport({ width: 830, height: 720, deviceScaleFactor: 1.25 });
  await wait(650);
  await page.select('[aria-label="Move Products"]', "left");
  await wait();
  assert.ok((await map()).w >= 610);
  await page.waitForFunction(
    () => document.querySelector(".rd-workspace[data-stacked]") !== null,
    { timeout: 5000 },
  );
  await page.setViewport({ width: 760, height: 570, deviceScaleFactor: 1.25 });
  await page.waitForSelector(".rd-layout", { visible: true });
  assert.ok(await page.$('[data-mode="edit"] .rd-inspector'));
  await page.setViewport({ width: 1468, height: 950, deviceScaleFactor: 1.25 });
  await page.waitForSelector(".rd-layout");
  await wait(550);
  assert.ok((await map()).x > 100);
  await fullMap();
  await page.evaluate(() => localStorage.setItem("hookecho-dock-v1:", '{"type":"row","children":[]}'));
  await wait(600);
  await open();
  assert.deepEqual(await map(), initial);
  // Upgrade an existing five-panel dock without changing its side or column width.
  await fullMap();
  await page.waitForSelector(".rr-logo");
  await page.evaluate(() => {
    const group = (...components) => ({
      type: "tabset",
      children: components.map((component) => ({ type: "tab", component })),
    });
    localStorage.setItem(
      "hookecho-dock-v1:",
      JSON.stringify({
        type: "row",
        children: [
          {
            type: "row",
            weight: 22,
            children: [group("Products", "Views"), group("Tools"), group("Playback")],
          },
          { ...group("Map"), weight: 78 },
        ],
      }),
    );
  });
  await open();
  assert.ok(Math.abs((await map()).x - (await area(".rd-layout")).w * 0.22) < 10, "Migration lost the original split");
  for (const panel of ["Station", "Scale"]) assert.equal((await page.$$(tab(panel))).length, 1, panel);
  assert.deepEqual(errors, []);
  console.log("FlexLayout radar dock passed");
} catch (error) {
  console.error(errors);
  if (process.env.HOOKECHO_LAYOUT_OUTPUT)
    await page.screenshot({ path: process.env.HOOKECHO_LAYOUT_OUTPUT + "/dock-failure.png" }).catch(() => {});
  throw error;
} finally {
  await browser.close();
}
