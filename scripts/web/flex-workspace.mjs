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
  const scene = "#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z";
  await page.goto(base + scene, { waitUntil: "domcontentloaded" });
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
  const tab = (name) => "#flexlayout-tabbutton-dock-" + name;
  const map = () => area("#hookecho");
  await page.waitForSelector(".rr-start");
  assert.equal(await page.$(".rd-workspace"), null, "Existing Inset profiles keep their full map");
  assert.equal((await page.$$(".rr-start")).length, 1);
  assert.equal(await page.$('.rr-flex, [aria-label="FlexLayout"], [aria-label="Arrange radar"]'), null);
  const full = await map();
  // Both events arrive before the dynamically imported dock is ready.
  await page.$eval(".rr-start", (button) => {
    button.click();
    button.click();
  });
  await page.waitForSelector('[data-template-id="flex"][data-mode="edit"] [data-product]');
  await wait(800);
  await shot("flex-start");
  assert.equal((await page.$$(".flexlayout__border_button")).length, 5);
  const original = await map();
  const warnings = '.rd-feature [data-control="Warnings"]';
  await page.locator(".flexlayout__border_button ::-p-text(Warnings)").click();
  await page.locator(warnings).click();
  const panel = '.rd-region[data-panel="Warnings panel"]';
  await page.waitForSelector(panel, { visible: true, timeout: 5000 });
  await wait(500);
  await page.locator(".flexlayout__border_button ::-p-text(Warnings)").click();
  await wait(500);
  const alertTab = await area(panel);
  const close = await targetPoint(page, "Close alert panel");
  assert(close.x > alertTab.x && close.x < alertTab.x + alertTab.w);
  await page.mouse.click(close.x, close.y);
  await page.waitForSelector(panel, { hidden: true, timeout: 4000 });
  await wait(450);
  assert.deepEqual(await map(), original);
  const grip = await area(tab("Map"));
  await slide(
    tab("Map"),
    original.x + 4 - grip.x - grip.w / 2,
    original.y + original.h / 2 - 15 - grip.y - grip.h / 2,
  );
  await shot("flex-map");
  assert.ok((await map()).h > original.h + 45, "Map should move into its own column");
  await page.click('[title="Undo layout change"]');
  await wait();
  assert.deepEqual(await map(), original);
  await page.click(".rd-realtime input");
  assert.equal(await page.$eval(".rd-realtime input", (el) => el.checked), false);
  await page.click('[title="Add tab beside Products"]');
  await page.type(".rd-inspector input", "velocity");
  await page.click('[data-add="VEL"]');
  await page.click('[data-side="center"]');
  await page.waitForSelector('.rd-single [data-product="VEL"]', { visible: true, timeout: 4000 });
  await page.click('.rd-single [data-product="VEL"]');
  await page.waitForSelector('[data-product="VEL"][aria-pressed="true"]', { timeout: 5000 });
  await page.select('[aria-label="Move VEL"]', "pin");
  await page.waitForSelector('[aria-label="Move VEL"] option[value="pin"]');
  assert.equal(
    await page.$eval('[aria-label="Move VEL"] option[value="pin"]', (el) => el.textContent),
    "Unpin tab",
  );
  await page.select('[aria-label="Move VEL"]', "pin");
  await page.click(tab("VEL") + " .flexlayout__tab_button_trailing");
  await page.click('[title="Add tab beside Products"]');
  await page.click('[data-add="Tilt"]');
  await page.select('[aria-label="More destinations"]', "float");
  await page.waitForSelector('.flexlayout__float_window [data-control="Tilt"]', { timeout: 4000 });
  await shot("flex-float");
  await page.click(tab("Tilt") + " .flexlayout__tab_button_trailing");
  await page.waitForSelector(".flexlayout__float_window", { hidden: true, timeout: 4000 });
  await page.click(
    '.flexlayout__tabset_tabbar_outer:has([aria-label="Move Products"]) [title="Maximize tabset"]',
  );
  await page.waitForSelector("#hookecho", { hidden: true, timeout: 4000 });
  await page.click('[title="Restore panels"]');
  await page.waitForSelector("#hookecho", { visible: true, timeout: 4000 });
  // Restoring the canvas can remount the tab strip on the next layout pass.
  await page.locator('[title="Add tab beside Products"]').click();
  await page.type(".rd-inspector input", "Tilt");
  const button = '[data-add="Tilt"]';
  const box = await area(button);
  await slide(button, original.x + 24 - box.x - box.w / 2, original.y + original.h / 2 - box.y - box.h / 2);
  await shot("flex-split");
  await page.waitForSelector(tab("Tilt"), { timeout: 4000 });
  assert.ok((await map()).x > original.x + 100);
  assert.equal(await page.$(".rr-dragging-tab"), null);
  await page.select('[aria-label="Move Tilt"]', "pin");
  await page.click(tab("Products") + " .flexlayout__tab_button_trailing");
  await page.click(".rd-finish");
  await page.waitForSelector('[data-template-id="flex"][data-mode="use"]', { timeout: 4000 });
  // The preference must work on a normal launch without a dock deep link.
  await page.evaluate((hash) => history.replaceState(null, "", location.pathname + hash), scene);
  await page.reload({ waitUntil: "domcontentloaded" });
  await page.waitForSelector('[data-template-id="flex"][data-mode="use"] .rd-map', { timeout: 15000 });
  const rail = ".flexlayout__border_button";
  const drawer = (label) =>
    page
      .locator(rail + " ::-p-text(" + label + ")")
      .setTimeout(4000)
      .click();
  await drawer("Scale");
  await page.waitForSelector(".rd-layout .rd-scale canvas", { visible: true, timeout: 4000 });
  await drawer("Scale");
  await page.waitForSelector(".rd-layout .rd-scale canvas", { hidden: true, timeout: 4000 });
  await page.keyboard.press("e");
  await page.waitForSelector('[data-mode="edit"] .rd-inspector');
  assert.equal(
    await page.$eval('[aria-label="Move Tilt"] option[value="pin"]', (el) => el.textContent),
    "Unpin tab",
  );
  await page.setViewport({ width: 820, height: 560, deviceScaleFactor: 1.25 });
  await page.waitForSelector(".rd-workspace[data-stacked]");
  await page.click('[aria-label="Collapse editor"]');
  await page.waitForSelector(".rd-add:enabled");
  await page.waitForSelector(tab("Tilt"), { timeout: 3000 });
  await page.click(".rd-add");
  await page.waitForSelector(".rd-inspector");
  await page.click('[aria-label="Collapse editor"]');
  await page.waitForSelector(".rd-inspector", { hidden: true });
  await shot("flex-small");
  await page.setViewport({ width: 1468, height: 950, deviceScaleFactor: 1.25 });
  await page.waitForSelector(".rd-workspace:not([data-stacked])");
  await page.waitForSelector(tab("Tilt"), { timeout: 4000 });
  assert.equal(await page.$(tab("Products")), null);
  await page.click(".rd-add");
  await page.click('[data-add="Products"]');
  await page.select('[aria-label="More destinations"]', "drawer-bottom");
  await drawer("Products");
  await page.waitForSelector('[data-product="VEL"]', { visible: true, timeout: 4000 });
  await page.click(".rd-inspector nav button:last-child");
  await page.click('[title="Reset My workspace"]');
  await wait();
  assert.deepEqual(await map(), original);
  await page.click(".rd-finish");
  assert.equal(await page.$(".rd-workspace header .rd-all"), null);
  await page.click('.rd-layout [aria-label="Search tools and products"]');
  await page.type(".rd-search input", "velocity");
  await page.waitForFunction(() => document.querySelector(".rd-results").innerText.includes("Velocity"));
  await page.keyboard.press("Escape");
  await page.waitForSelector(".rd-search", { hidden: true, timeout: 3000 });
  await page.click(".rd-templates");
  await page.click(".rt-full-map");
  await page.waitForSelector(".rr-start");
  assert.equal(await page.$(".rd-layout"), null);
  await page.reload({ waitUntil: "domcontentloaded" });
  await page.waitForSelector(".rr-start");
  assert.equal(await page.$(".rd-workspace"), null, "Full map opts out on the next visit");
  assert.deepEqual(await map(), full);
  await slide('[data-tool="1"]', 80, 252);
  await page.waitForSelector('.flexlayout__float_window [data-control="MRMS"]', { timeout: 5000 });
  assert.equal(await page.$(".rr-inspector"), null);
  await page.click('[title="Undo layout change"]');
  await page.waitForSelector('.rd-tools [data-control="MRMS"]', { visible: true, timeout: 5000 });
  await page.click(".rd-cancel");
  await page.waitForSelector(".rr-start");
  await page.keyboard.press("e");
  await page.waitForSelector('[data-template-id="flex"][data-mode="edit"] .rd-map');
  await page.click(".rd-templates");
  await page.waitForSelector('[data-template="focus"]');
  await page.click('[data-template="focus"]');
  await page.waitForSelector('[data-template-id="focus"][data-mode="use"]');
  const switchTo = async (id) => {
    await page.click(".rd-templates");
    await page.locator(`[data-template="${id}"]`).click();
  };
  const addLayers = async () => {
    await page.click(".rd-edit");
    await page.locator('[data-add="Layers"]').click();
    await page.click('[data-side="right"]');
    await page.waitForSelector(tab("Layers"), { visible: true, timeout: 5000 });
    await page.locator(".rd-inspector nav ::-p-text(Shortcuts)").click();
    await page.locator('[aria-label="Hide Layers"]').click();
    await page.waitForSelector('[aria-label="Show Layers"]');
  };
  const confirmLeave = "dialog.rd-search[open] .rd-manage";
  await addLayers();
  await page.click('[title="Undo layout change"]');
  await page.waitForSelector('[aria-label="Hide Layers"]', { timeout: 4000 });
  await page.click('[title="Redo layout change"]');
  await page.waitForSelector('[aria-label="Show Layers"]', { timeout: 4000 });
  await page.click(".rd-templates");
  await page.locator(".rt-footer ::-p-text(Radar controls)").click();
  await page.waitForSelector(confirmLeave, { timeout: 4000 });
  await page.locator(confirmLeave + " ::-p-text(Keep editing)").click();
  await page.waitForSelector(confirmLeave, { hidden: true });
  assert.ok(await page.$(tab("Layers")));
  assert.ok(await page.$('[aria-label="Show Layers"]'));
  for (const save of [false, true]) {
    if (save) await addLayers();
    await switchTo("station");
    const choice = save ? "Save & leave" : "Discard & leave";
    await page.locator(confirmLeave + " ::-p-text(" + choice + ")").click();
    await page.waitForSelector('[data-template-id="station"][data-mode="use"]');
    await switchTo("focus");
    await page.waitForSelector('[data-template-id="focus"][data-mode="use"] .rd-map');
    assert.equal(!!(await page.$(tab("Layers"))), save, choice + " must apply to the panel arrangement");
    await page.click(".rd-edit");
    await page.locator(".rd-inspector nav ::-p-text(Shortcuts)").click();
    await page.waitForSelector(save ? '[aria-label="Show Layers"]' : '[aria-label="Hide Layers"]', {
      timeout: 4000,
    });
    await page.click(".rd-cancel");
    await page.waitForSelector('[data-template-id="focus"][data-mode="use"]');
  }
  await page.click(".rd-templates");
  await page.waitForSelector(".rt-flex");
  await page.click(".rt-flex");
  await page.waitForSelector('[data-template-id="flex"][data-mode="edit"] .rd-map');
  assert.equal((await page.$$(rail)).length, 5);
  assert.deepEqual(errors, []);
  console.log("FlexLayout panel library passed");
} catch (error) {
  console.error(errors);
  if (process.env.HOOKECHO_LAYOUT_OUTPUT)
    await page.screenshot({ path: process.env.HOOKECHO_LAYOUT_OUTPUT + "/flex-failure.png" }).catch(() => {});
  throw error;
} finally {
  await browser.close();
}
