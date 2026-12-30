// Real browser gestures against the desktop workbench and the same saved radar profile.
import assert from "node:assert/strict";
import puppeteer from "puppeteer";
import { installUiTargets, targetPoint, clickTarget } from "./fixtures/ui.mjs";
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
const order = () => page.$$eval(selector, (buttons) => buttons.map((b) => b.textContent));
const rows = () => page.$$eval(".rr-row .rr-handle", (buttons) => buttons.map((b) => b.textContent));
const drag = async (list, from, to) => {
  const nodes = await page.$$(list);
  const a = await nodes[from].clickablePoint();
  const b = await nodes[to].clickablePoint();
  await page.mouse.move(a.x, a.y);
  await page.mouse.down();
  await page.mouse.move(b.x, b.y, { steps: 12 });
  await page.mouse.up();
};
const waitEditor = () => page.waitForSelector("dialog.rr-dialog[open]");
const closed = () => page.waitForSelector("dialog.rr-dialog", { hidden: true });
try {
  await installUiTargets(page);
  await page.setBypassServiceWorker(true);
  await page.setViewport({ width: 1468, height: 950, deviceScaleFactor: 1.25 });
  await page.evaluateOnNewDocument(() => {
    globalThis.__hookechoMapTraceEnabled = true;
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
  await fixtureRadar(page, {
    loopFrames: true,
    emptyOverlays: true,
    appOrigin: new URL(base).origin,
    // The double-click below must hit the map. A real archive warning at
    // that point opens its detail drawer, which disables layout editing.
    warningArchiveResponse: () => ({
      status: 200,
      contentType: "application/geo+json",
      body: JSON.stringify({ type: "FeatureCollection", features: [] }),
    }),
  });
  await page.goto(base + "#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z", { waitUntil: "domcontentloaded" });
  await page.waitForSelector(selector);
  const original = await order();
  assert.deepEqual(original, [
    "Layers",
    "MRMS",
    "SPC",
    "Places",
    "Map & colors",
    "Forecast",
    "Settings",
    "Map tools",
    "Field mode",
    "Broadcast",
  ]);
  const field = await targetPoint(page, "Toggle Field mode");
  assert.equal(
    await page.evaluate(({ x, y }) => document.elementFromPoint(x, y)?.closest("button")?.textContent, field),
    "Field mode",
  );
  const selected = (label) =>
    page.waitForSelector('.rr-views button[aria-label="' + label + '"][aria-pressed=true]');
  await selected("Radar");
  assert.ok(
    await page.$eval(
      ".rr-views [aria-label=Radar]",
      (button) => parseFloat(getComputedStyle(button).borderTopLeftRadius) >= button.offsetHeight / 2,
    ),
    "The default desktop should load the rounded view switcher",
  );
  await page.click(".rr-views [aria-label=Dual]");
  await selected("Dual");
  await targetPoint(page, "Analysis map 2");
  // At the desktop breakpoint the editor must stay off the analysis header.
  await page.setViewport({ width: 820, height: 600, deviceScaleFactor: 1.25 });
  await page.waitForFunction(() => document.querySelector(".rr-views")?.getBoundingClientRect().left < 25);
  assert.ok(
    await page.$eval(".rr-start", (button) => {
      const r = button.getBoundingClientRect();
      return (
        r.bottom <= 60 && button.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2))
      );
    }),
    "Edit layout should remain clickable in the compact toolbar",
  );
  await page.evaluate(() => dispatchEvent(new Event("beforeinstallprompt", { cancelable: true })));
  await page.waitForSelector("#install-prompt", { visible: true });
  assert.ok(await page.$eval("#install-prompt", (el) => el.getBoundingClientRect().top > 200));
  await page.click(".rr-start");
  await page.waitForSelector("#install-prompt", { hidden: true });
  await page.waitForSelector('[data-mode="edit"] .rd-map');
  await page.waitForSelector('[data-control="Dual"] [aria-pressed="true"]');
  await page.click(".rd-cancel");
  await page.waitForSelector(".rr-start");
  await page.setViewport({ width: 1468, height: 950, deviceScaleFactor: 1.25 });
  await page.waitForSelector(".rr-logo");
  await page.click(".rr-views [aria-label=Radar]");
  await selected("Radar");
  await page.waitForSelector(selector);
  await clickTarget(page, "Choose radar station");
  await targetPoint(page, "Radar site search");
  await clickTarget(page, "Close");
  await page.waitForFunction(() => !globalThis.__hookechoUiTargets.controls["Radar site search"]);
  await page.waitForSelector(selector);
  await drag(selector, 0, 2);
  await waitEditor();
  assert.deepEqual((await rows()).slice(0, 3), ["MRMS", "SPC", "Layers"]);
  await page.click('[aria-label="Undo"]');
  assert.deepEqual(await rows(), original);
  await page.click('[aria-label="Redo"]');
  await drag(".rr-handle", 2, 1);
  assert.deepEqual((await rows()).slice(0, 3), ["MRMS", "Layers", "SPC"]);
  await clickTarget(page, "Save pins");
  await closed();
  await page.waitForFunction(
    () => JSON.parse(localStorage.getItem("hookecho-settings")).toolbar?.pins?.[0] === "Mrms",
  );
  await page.evaluate(() => history.replaceState(null, "", "#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z"));
  await page.reload({ waitUntil: "domcontentloaded" });
  await page.waitForSelector(selector);
  assert.equal((await order())[0], "MRMS");
  // After restoring toolbar changes, map gestures still reach the canvas,
  // while double-clicking a control in the editor never zooms the map.
  await page.waitForFunction(() => globalThis.__hookechoMapTrace?.frames.at(-1)?.[3] === 9);
  await page.keyboard.press("e");
  await page.waitForSelector('[data-mode="edit"] .rd-map');
  await page.click(".rd-cancel");
  await page.waitForSelector(".rr-start");
  await page.keyboard.down("Alt");
  await page.waitForSelector('[data-part="Logo"]');
  await page.click('[data-part="Logo"]');
  await page.keyboard.up("Alt");
  await page.waitForSelector(".rr-inspector");
  await page.click('[data-part="Logo"]', { count: 2 });
  await page.keyboard.press("Escape");
  await page.waitForSelector(".rr-start");
  await page.mouse.click(820, 390);
  await new Promise((resolve) => setTimeout(resolve, 750));
  assert.equal(await page.evaluate(() => globalThis.__hookechoMapTrace.frames.at(-1)[3]), 9);
  await page.mouse.click(820, 390, { count: 2, delay: 50 });
  await page.waitForFunction(() => Math.abs(globalThis.__hookechoMapTrace.frames.at(-1)[3] - 10) < 0.001, {
    timeout: 10000,
  });
  await page.mouse.wheel({ deltaY: 120 });
  await page.waitForFunction(() => globalThis.__hookechoMapTrace.frames.at(-1)[3] < 9.99, { timeout: 10000 });
  await page.setViewport({ width: 960, height: 680 });
  await page.waitForFunction(() => document.querySelectorAll("[data-tool]").length < 10);
  await page.click("#radar-desktop [aria-haspopup]");
  await waitEditor();
  await clickTarget(page, "Reset pins");
  await page.keyboard.press("Escape");
  await closed();
  assert.equal((await order())[0], "MRMS");
  await page.keyboard.press("t");
  await waitEditor();
  await page.click(".rr-parts button:last-child");
  await clickTarget(page, "Add chart");
  await targetPoint(page, "Chart source");
  await clickTarget(page, "Cancel");
  await page.waitForSelector(selector);
  await page.click("#radar-desktop [aria-haspopup]");
  await waitEditor();
  await page.click(".rr-parts button:nth-of-type(3)");
  await page.waitForSelector('[data-mode="edit"] #flexlayout-tabbutton-dock-Playback');
  await page.click(".rd-cancel");
  await page.waitForSelector(selector);
  await page.click("#radar-desktop [aria-haspopup]");
  await waitEditor();
  await clickTarget(page, "Map profile");
  await targetPoint(page, "Move Playback");
  await clickTarget(page, "Move Playback");
  const width = await page.evaluate(() => globalThis.__hookechoUiTargets.controls["Move Playback"][0].w);
  await clickTarget(page, "Enlarge control");
  // Wait for the updated panel and its hit regions before leaving the editor.
  await page.waitForFunction(
    (before) => globalThis.__hookechoUiTargets.controls["Move Playback"]?.[0]?.w > before,
    {},
    width,
  );
  await page.evaluate(
    () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
  );
  await clickTarget(page, "Cancel");
  await page.waitForSelector(selector);
  await page.click("#radar-desktop [aria-haspopup]");
  await waitEditor();
  await clickTarget(page, "Map profile");
  await targetPoint(page, "Move Station");
  await page.waitForSelector(selector, { hidden: true });
  // A missing optional module must leave the original canvas fully usable.
  const client = await page.createCDPSession();
  await client.send("Network.enable");
  await client.send("Network.setBlockedURLs", { urls: ["*radar-ui-*.js*"] });
  await page.evaluate(() => history.replaceState(null, "", "#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z"));
  await page.reload({ waitUntil: "domcontentloaded" });
  await targetPoint(page, "Edit top bar");
  await page.waitForFunction(() => !document.getElementById("boot"));
  await clickTarget(page, "Edit top bar");
  await targetPoint(page, "Save pins");
  assert.equal(await page.$("#radar-desktop"), null);
  assert.deepEqual(errors, []);
  console.log(
    "React desktop controls, scaling, pointer reorder, history, save/reload, cancel and layout handoff passed",
  );
} catch (error) {
  console.error(errors, await order(), await rows());
  if (process.env.HOOKECHO_LAYOUT_OUTPUT)
    await page.screenshot({ path: process.env.HOOKECHO_LAYOUT_OUTPUT + "/react-failure.png" });
  throw error;
} finally {
  await browser.close();
}
