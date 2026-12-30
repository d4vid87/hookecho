// Exercise every FlexLayout template on the release radar, including the canvas picker.
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as wait } from "node:timers/promises";
import puppeteer from "puppeteer";
import { installUiTargets, targetPoint, clickTarget, openRadarPalettes, waitForPalettePanel } from "./fixtures/ui.mjs";
import { fixtureRadar } from "./fixtures/radar.mjs";

const base = process.env.HOOKECHO_BASE_URL ?? "http://127.0.0.1:4399/";
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_BIN,
  args: ["--no-sandbox", "--enable-unsafe-swiftshader", "--use-gl=angle", "--use-angle=swiftshader"],
});
const page = await browser.newPage();
const downloads = await mkdtemp(join(tmpdir(), "hookecho-palettes-"));
const errors = [];
page.on("pageerror", (error) => errors.push(error.message));
try {
  const session = await page.createCDPSession();
  await session.send("Page.setDownloadBehavior", { behavior: "allow", downloadPath: downloads });
  await installUiTargets(page);
  await page.setBypassServiceWorker(true);
  await page.setViewport({ width: 1468, height: 950, deviceScaleFactor: 1 });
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
  await page.goto(base + "?dock=station#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z", { waitUntil: "domcontentloaded" });
  const panel = '.rd-region[data-panel="Colors panel"]';
  const click = (name) => clickTarget(page, name);
  const waitSaved = async (code, name) => page.waitForFunction((code, name) => {
    const value = JSON.parse(localStorage.getItem("hookecho-settings"))?.palettes?.[code];
    return name ? value === "builtin:" + name : !value;
  }, { timeout: 6500 }, code, name);
  const shot = async (name) => process.env.HOOKECHO_LAYOUT_OUTPUT &&
    page.screenshot({ path: process.env.HOOKECHO_LAYOUT_OUTPUT + "/" + name + ".png" });
  const close = async () => {
    await click("Close controls");
    await page.waitForSelector(panel, { hidden: true, timeout: 6000 });
  };
  const legend = () => page.$eval(".rd-scale canvas", (scale) => scale.toDataURL());
  const choices = [
    ["REF", "Rain intensity", "X-Ray"],
    ["VEL", "Velocity", "UCAR"],
    ["CC", "Correlation coefficient", "WTVA CC"],
    ["ZDR", "Differential reflectivity", "CASA WDSSII"],
    ["SW", "Spectrum width", "Zach Wx"],
    ["PHI", "Differential phase", "ROC"],
    ["KDP", "Specific differential phase", "CMRmap"],
  ];
  const layouts = ["station", "focus", "watch", "compare", "replay", "field", "layers", "volume", "forecast", "wide"];
  // Check both sides of the compact header breakpoints in an actual replay.
  await page.waitForSelector(".rd-date");
  for (const width of [1366, 1281, 1101, 991, 820, 768, 393, 1468]) {
    await page.setViewport({ width, height: 900 });
    await page.waitForFunction((width) => {
      const bar = document.querySelector(".rd-workspace header");
      return bar?.clientWidth === width && [".he-talk", ".rd-palettes", ".rd-theme", ".rd-edit"].every((key) => {
        const button = bar.querySelector(key);
        const r = button?.getBoundingClientRect();
        return r?.width >= 30 && r.width <= 40 && r.height >= 30 && r.left >= 0 && r.right <= width &&
          button.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
      });
    }, { timeout: 5000 }, width);
  }
  // The linked template can request a second product absent from the test
  // volume. Exercise replay sizing above while the original scan is selected.
  for (const [i, layout] of layouts.entries()) {
    if (i) {
      await page.click(".rd-templates");
      await page.waitForSelector(".rt-dialog[open]");
      await page.click('[data-template="' + layout + '"]');
    }
    await page.waitForSelector('[data-mode="use"][data-template-id="' + layout + '"]');
    await openRadarPalettes(page);
    if (i === 0) await shot("palettes");
    const before = i === 0 && await legend();
    const action = choices[i];
    if (action) {
      const [code, title, name] = action;
      const tab = title + " palette";
      await click(tab);
      await page.waitForFunction((tab) => Object.keys(globalThis.__hookechoUiTargets.controls)
        .some((key) => key.startsWith(tab + ": ")), { timeout: 7000 }, tab);
      // egui hit-tests against the previous pass. Let the resized panel
      // render again before clicking the newly positioned search field.
      if (code === "CC") {
        await page.setViewport({ width: 1366, height: 768 });
        await page.waitForFunction(() => {
          const targets = globalThis.__hookechoUiTargets.controls;
          return targets["REF mask Off"] && !Object.keys(targets)
            .some((key) => key.startsWith("Correlation coefficient palette: "));
        });
        await waitForPalettePanel(page);
        const pass = await page.evaluate(() => globalThis.__hookechoUiTargets.pass);
        await page.waitForFunction((first) => globalThis.__hookechoUiTargets.pass > first, {}, pass);
      }
      await click("Search radar palettes");
      await page.waitForFunction(() => document.activeElement?.tagName === "INPUT", { timeout: 7000 });
      await page.keyboard.type(name.toLowerCase(), { delay: 50 });
      // A matching row can already be visible before egui consumes the last key.
      await page.waitForFunction((title, name) => {
        const rows = Object.keys(globalThis.__hookechoUiTargets.controls).filter((key) => key.startsWith(title + ": "));
        return rows.length === 1 && rows[0] === title + ": " + name;
      }, {}, tab, name);
      if (code === "CC") {
        // In a short Warning desk the filter section must yield to the matches.
        assert(!await page.evaluate(() => globalThis.__hookechoUiTargets.controls["REF mask Off"]));
        await shot("cc-search");
      }
      await click(tab + ": " + name);
      await waitSaved(code, name);
      if (i === 0) {
        await page.waitForFunction((before) => document.querySelector(".rd-scale canvas")?.toDataURL() !== before, {}, before);
        assert.notEqual(await legend(), before);
      }
      await click("Clear palette search");
      if (code === "CC") await targetPoint(page, "REF mask Off");
      console.log(layout, code, name);
    } else {
      const [code, name] = [["MEHS", "AWIPS"], ["ET", "Enhanced"], ["VIL", "RWhite"]][i - choices.length];
      await click("Radar layer palettes");
      await targetPoint(page, "MEHS");
      await click(code);
      await click(code + " palette: " + name);
      await waitSaved(code, name);
      if (i === 7) await shot("layers");
      await click("Default layer colors");
      await waitSaved(code, null);
      if (i === 9) {
        for (const [key, preset] of [["NROT", "Baron Lynx"], ["PTDS", "Apoc"]]) {
          await click(key);
          await click(key + " palette: " + preset);
          const file = join(downloads, key + "-" + preset + ".pal");
          const deadline = Date.now() + 8000;
          let data;
          while (!data && Date.now() < deadline) {
            data = await readFile(file, "utf8").catch(() => undefined);
            if (!data) await wait(100);
          }
          assert.ok(data?.includes("Product: " + key), "Expected a " + key + " download");
          assert.match(data, /^Color4?:/m);
          await waitSaved(key, null);
        }
      }
      console.log(layout, code, name);
    }
    await close();
    if (layout === "watch") await page.setViewport({ width: 1468, height: 900 });
  }
  await page.reload({ waitUntil: "domcontentloaded" });
  await page.waitForSelector('[data-mode="use"][data-template-id="wide"]');
  for (const [code, , name] of choices) await waitSaved(code, name);
  await openRadarPalettes(page);
  await click("Rain intensity palette");
  await click("Rain intensity palette: Ben's BR");
  await waitSaved("REF", null);
  await close();
  console.log("Per-product preferences, layer resets, .pal downloads and compact header passed");
  assert.deepEqual(errors, []);
} catch (error) {
  if (process.env.HOOKECHO_LAYOUT_OUTPUT)
    await page.screenshot({ path: process.env.HOOKECHO_LAYOUT_OUTPUT + "/failed.png" });
  console.error(await page.evaluate(() => Object.keys(globalThis.__hookechoUiTargets?.controls ?? {})));
  throw error;
} finally {
  await browser.close();
  await rm(downloads, { recursive: true, force: true });
}
