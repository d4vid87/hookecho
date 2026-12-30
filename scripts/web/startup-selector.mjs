// Release smoke. The selector must work before WebAssembly starts and hand
// each existing template to the real workspace without creating a custom copy.
import assert from "node:assert/strict";
import puppeteer from "puppeteer";
const base = new URL(process.env.HOOKECHO_BASE_URL ?? "http://127.0.0.1:4357/");
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_BIN,
  args: ["--no-sandbox", "--enable-unsafe-swiftshader", "--use-gl=angle", "--use-angle=swiftshader"],
});
try {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.setBypassServiceWorker(true);
  await page.evaluateOnNewDocument(() => {
    Object.defineProperty(navigator, "gpu", { value: undefined });
  });
  await page.setRequestInterception(true);
  let resume;
  const engine = new Promise((resolve) => {
    resume = resolve;
  });
  page.on("request", async (request) => {
    const url = new URL(request.url());
    if (url.pathname.endsWith(".wasm")) await engine;
    if (url.pathname === "/geo.json") return request.respond({ status: 200, body: "null" });
    if (/^https?:$/.test(url.protocol) && (url.origin !== base.origin || url.pathname.startsWith("/proxy/")))
      return request.abort("internetdisconnected");
    return request.continue();
  });
  const open = async (path = "?setup") => {
    await page.goto(new URL(path, base).href, { waitUntil: "domcontentloaded" });
    await page.waitForSelector("#su-layout");
  };
  await page.setViewport({ width: 1366, height: 768 });
  // The shipping URL must show the selector on first launch, even with the engine stalled.
  await open("");
  const ids = await page.$$eval("#su-layout option", (options) => options.map((x) => x.value));
  assert.equal(ids.length, 10);
  assert.equal(new Set(ids).size, 10);
  assert(!ids.includes("") && !ids.includes("inset"));
  assert.equal(await page.$(".su-custom"), null);
  assert.equal(await page.$eval(".su-star", el => getComputedStyle(el).backgroundColor), "rgb(237, 255, 0)");
  assert.equal(await page.$eval(".su-download", el => getComputedStyle(el).color), "rgb(255, 69, 69)");
  await page.click('[aria-label="Previous layout"]');
  assert.equal(await page.$eval("#su-layout", el => el.value), ids.at(-1));
  await page.click('[aria-label="Next layout"]');
  assert.equal(await page.$eval("#su-layout", el => el.value), "focus");
  assert.equal(ids[0], "focus");
  assert(await page.$("#boot"));
  const firstShot = await page.$eval(".su-monitor img", async (image) => {
    await image.decode();
    return [image.currentSrc, image.naturalWidth, image.naturalHeight, image.alt];
  });
  assert.match(firstShot[0], /radar-preview-focus-[A-Z0-9]{8}\.webp$/);
  assert.deepEqual(firstShot.slice(1), [1468, 950, "Open sky radar layout, KFWS archived scan"]);
  assert.equal(await page.$eval("#su-layout", (el) => el.selectedOptions[0].text), "Open sky");
  assert.match(await page.$eval('label[for="su-layout"]', el => el.textContent), /Default/);
  assert.match(await page.$eval(".su-preview figcaption", (el) => el.textContent), /Open sky \/ Midnight/);
  assert.equal(await page.$eval(".su-bar b", (el) => el.textContent), "KFWS");
  assert.equal(await page.$(".su-instruments"), null);
  await page.click('[aria-label="Enlarge preview"]');
  assert.equal(await page.$eval(".su-zoom[open] img", (image) => image.currentSrc), firstShot[0]);
  await page.keyboard.press("Escape");
  await page.waitForSelector(".su-zoom:not([open])");
  await page.focus('[aria-label="Next layout"]');
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.querySelector("#su-layout").value === "station");
  await page.click('[aria-label="Enlarge preview"]');
  await page.keyboard.press("Escape");
  await page.waitForSelector(".su-zoom:not([open])");
  assert(await page.$("#he-setup[open]"));
  assert.equal(await page.$eval("#setup-welcome", (h) => h.textContent), "Welcome to HOOKECHO");
  await page.click(".su-motion");
  assert.equal(await page.$eval(".su-rain", (el) => getComputedStyle(el).display), "none");
  await page.keyboard.press("Escape");
  resume();
  await page.waitForFunction(() => !document.querySelector("#boot"));
  await page.waitForFunction(
    () => !document.querySelector("#he-setup") && !location.search.includes("setup"),
  );
  assert(!(await page.evaluate(() => JSON.parse(localStorage.getItem("hookecho-settings"))?.setup_done)));
  // Skipping on the first visit still lands on the desktop default.
  await page.waitForSelector('[data-mode="use"][data-template-id="focus"]');
  await page.waitForFunction(() => !!window.__hookechoTheme?.ground);
  assert.deepEqual(
    await page.evaluate(() => [document.documentElement.dataset.colorway, window.__hookechoTheme.ground.slug]),
    ["Midnight", "obsidian"],
    "The actual radar must match the theme and basemap shown at first launch",
  );
  const stationAlert = '.rd-station [data-control="Warnings"] .rd-alert';
  const headerAlert = 'header .rd-alert';
  await page.waitForSelector(headerAlert, { visible: true });
  for (const id of ids) {
    await open();
    if (id === "focus") {
      assert.equal(await page.$eval("#su-layout", el => el.value), id);
    } else {
      await page.select("#su-layout", id);
    }
    await page.$eval(".su-monitor img", (image) => image.decode());
    assert((await page.$eval(".su-monitor img", (image) => image.src)).includes("preview-" + id + "-"));
    await page.click(".su-primary");
    await page.waitForSelector(".su-themes button");
    assert.equal((await page.$$(".su-themes button")).length, 12);
    assert.equal(await page.$(".su-custom"), null);
    await page.click(id === "station" ? '[data-target="Dusk"]' : '[data-target="Midnight"]');
    await page.click(".su-primary");
    await page.waitForSelector("[data-target=KTLX]");
    await page.click("[data-target=KTLX]");
    await page.waitForSelector('[data-mode="use"][data-template-id="' + id + '"]', { timeout: 10000 });
    await page.waitForFunction((id) => localStorage.getItem("hookecho-dock-active-v1:") === id, {}, id);
    assert(!(await page.$("#he-setup")));
    const selected = id === "station" ? "Dusk" : "Midnight";
    await page.waitForFunction(key => document.documentElement.dataset.colorway === key, {}, selected);
    const themePicker = '.rd-workspace button[aria-label="Choose theme"]';
    await page.waitForSelector(themePicker, {visible: true});
    if (id === "focus") {
      // Even with the feed offline, users can cancel automatic playback before the first scan.
      const pause = '.rd-transport button[title="Pause loop"]:enabled';
      await page.waitForSelector(pause, {visible: true});
      await page.click(pause);
      await page.waitForSelector('.rd-transport button[title="Play loop"]:disabled', {visible: true});
    }
    if (id === "station") {
      await page.waitForSelector(stationAlert, { visible: true });
      assert.equal(await page.$(headerAlert), null);
      assert(await page.$eval(stationAlert, (button) => {
        const station = button.closest(".rd-station");
        const rect = button.getBoundingClientRect();
        return rect.top >= station.querySelector('[data-control="Site"]').getBoundingClientRect().bottom &&
          rect.bottom <= station.querySelector('[data-control="Source"]').getBoundingClientRect().top &&
          button.querySelector(".rd-feed").textContent.length > 0;
      }), "Warnings and feed status sit immediately under the station");
      await page.click("#flexlayout-tabbutton-dock-Places");
      await page.waitForSelector(headerAlert, { visible: true });
      await page.click("#flexlayout-tabbutton-dock-Station");
      await page.waitForSelector(stationAlert, { visible: true });
      assert.equal(await page.$(headerAlert), null);
      await page.click(stationAlert);
      await page.waitForSelector(stationAlert + '[aria-pressed="true"]', { timeout: 5000 });
      await page.click(stationAlert);
      await page.waitForSelector(stationAlert + '[aria-pressed="false"]', { timeout: 5000 });
      await page.reload({ waitUntil: "domcontentloaded" });
      await page.waitForSelector('[data-mode="use"][data-template-id="station"]');
      assert.equal(await page.$("#he-setup"), null, "Setup must stay closed on a returning visit");
      assert.equal(
        await page.evaluate(() => JSON.parse(localStorage.getItem("hookecho-settings")).colorway),
        "Dusk",
      );
      await page.locator(themePicker).click();
      await page.waitForSelector(".rr-theme-picker[open]");
      const active = '.rr-samples [aria-pressed="true"]';
      assert.equal(await page.$eval(active, b => b.textContent.trim()), "Dusk");
      await page.click(".rr-samples button:last-child");
      await page.waitForFunction(() => document.documentElement.dataset.colorway === "Orbit" &&
        JSON.parse(localStorage.getItem("hookecho-settings")).basemap === "orbit");
      assert(await page.$('[data-mode="use"][data-template-id="station"]'));
      assert.equal(await page.evaluate(() => localStorage.getItem("hookecho-dock-active-v1:")), id);
    }
    console.log("Setup opened", id);
  }
  // Existing Full map users can cancel setup unchanged or accept the desktop default.
  await page.click(".rd-templates");
  await page.waitForSelector(".rt-full-map");
  await page.click(".rt-full-map");
  await page.waitForSelector(".rr-start");
  await open();
  assert.equal(await page.$eval("#su-layout", el => el.value), "focus");
  await page.click(".su-cancel");
  await page.waitForSelector(".rr-start");
  assert.equal(await page.evaluate(() => localStorage.getItem("hookecho-use-template-v1:")), null);
  await open();
  await page.click(".su-primary");
  await page.waitForSelector("[data-target=Midnight]");
  await page.click(".su-primary");
  await page.waitForSelector("[data-target=KTLX]");
  await page.click("[data-target=KTLX]");
  await page.waitForSelector('[data-mode="use"][data-template-id="focus"]');
  assert.equal(await page.evaluate(() => localStorage.getItem("hookecho-use-template-v1:")), "1");
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
