// Lite stays available to people who explicitly bookmark /lite/. Normal and
// embedded radar URLs must start the full WebGL viewer (see smoke.mjs).
import assert from "node:assert/strict";
import { fixtureRadar } from "./fixtures/radar.mjs";
import { installUiTargets, targetPoint } from "./fixtures/ui.mjs";

// All browser measurements agree on the panel height even with navigation
// covering its lower edge. The dedicated bookmark also works with a generic UA.
export async function checkRF27Bookmark(page, base) {
  await page.setUserAgent("Mozilla/5.0 (Linux; Android) SamsungBrowser/19.0 Chrome/108.0 Mobile");
  await page.setViewport({ width: 720, height: 1280, hasTouch: true });
  await installUiTargets(page);
  const radar = new URL("/?hub=rf27#goto=KFWS,-97.3031,32.5731,8", base);
  await page.goto(radar.href, { waitUntil: "domcontentloaded" });
  await page.waitForFunction(() => !document.getElementById("boot") &&
    document.getElementById("hookecho")?.height > 0, { timeout: 60000 });
  assert(await page.evaluate(() => {
    const canvas = document.getElementById("hookecho");
    return window.hookechoFamilyHub && document.documentElement.dataset.screenWake === "held"
      && canvas.width === 720 && canvas.height >= 1000 && canvas.height <= 1060;
  }), "RF27 must leave space for the appliance browser bars");
  // The analyst build has a different toolbar. Check the actual button on
  // the public radar viewer, where the reported clipping occurred.
  if (await page.evaluate(() => !!__hookechoUiTargets.controls["Tools"] && !__hookechoUiTargets.controls["Map controls"])) {
    const tools = await targetPoint(page, "Tools");
    await page.touchscreen.tap(tools.x, tools.y);
  }
  if (await page.evaluate(() => !!__hookechoUiTargets.controls["Tools"] || !!__hookechoUiTargets.controls["Map controls"])) {
    const { x, y } = await targetPoint(page, "Map controls");
    assert(y < 1060, "Controls must be above the browser bar");
    const overview = await targetPoint(page, "National Overview");
    assert(overview.y < 1060, "The radar view switch must be above the browser bar");
    await page.touchscreen.tap(x, y);
    await targetPoint(page, "Close controls");
  }
  console.log("RF27 full viewer fits above the browser bars");
}

// Browser bars on the older fridge can shrink the visible page without changing
// the layout viewport. Both the display and eframe's input surface must resize.
async function checkVisibleHeight(page) {
  const original = page.viewport();
  await page.setViewport({ ...original, width: 720, height: 1280 });
  const fits = height => page.waitForFunction(expected => {
    const canvas = document.getElementById("hookecho");
    return canvas.getBoundingClientRect().height === expected && canvas.height === expected;
  }, { timeout: 10000 }, height);
  await fits(1280);
  await page.evaluate(() => {
    Object.defineProperty(visualViewport, "height", { configurable: true, value: 1090 });
    visualViewport.dispatchEvent(new Event("resize"));
  });
  await fits(1090);
  await page.evaluate(() => {
    delete visualViewport.height;
    window.dispatchEvent(new Event("pageshow"));
  });
  await fits(1280);
  await page.setViewport(original);
  await fits(original.height);
  console.log("Family Hub canvas follows the visible height and recovers after resume");
}

// Exercise the portrait map even on the static CI server where feeds are offline.
export async function checkFamilyHubZoom(page) {
  const { width, height } = page.viewport();
  // Start both fingers away from the analyst sidebars and the viewer's top/bottom bars.
  const fingers = spread => [-1, 1].map((side, id) => ({
    x: width / 2, y: height / 2 + side * spread, id: id + 1,
  }));
  await page.waitForFunction(() => globalThis.__hookechoMapTrace?.frames.length);
  const session = await page.target().createCDPSession();
  const touch = async (type, touchPoints) => {
    await session.send("Input.dispatchTouchEvent", { type, touchPoints });
    // A browser paint can precede the WASM map consuming an input event on SwiftShader.
    const count = await page.evaluate(() => __hookechoMapTrace.frames.length);
    await page.waitForFunction(n => __hookechoMapTrace.frames.length > n, { timeout: 15000 }, count);
  };
  const pinch = async (start, spreads) => {
    await touch("touchStart", fingers(start).slice(0, 1));
    await touch("touchStart", fingers(start));
    for (const spread of spreads) await touch("touchMove", fingers(spread));
    await touch("touchEnd", []);
  };
  try {
    await session.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 2 });
    const zoom = () => page.evaluate(() => __hookechoMapTrace.frames.at(-1)[3]);
    const initial = await zoom();
    await pinch(260, [205, 150, 100, 55]);
    await pinch(260, [190, 120, 75, 35]);
    const wide = await zoom();
    assert(wide < initial - 3, `Family Hub pinches did not widen the map: ${initial} → ${wide}`);
    // A separate gesture must still move the camera once the wide view is displayed.
    await pinch(55, [90, 130, 180]);
    assert(await zoom() > wide + 0.2, "Family Hub map stopped responding after zoom-out");
    assert(await page.evaluate(() => {
      const gl = document.getElementById("hookecho").getContext("webgl2");
      return gl && !gl.isContextLost() && !new URL(location.href).searchParams.has("relaunched");
    }), "Family Hub lost its renderer during zoom-out");
    console.log(`Family Hub map zoomed out from ${initial} to ${wide} and back in`);
  } finally {
    await session.detach();
  }
  await checkVisibleHeight(page);
}

export async function checkExplicitLite(page, base) {
  const requests = [];
  page.on("request", request => requests.push(new URL(request.url()).pathname));
  await page.setViewport({ width: 1080, height: 1840, hasTouch: true });
  await fixtureRadar(page, { emptyOverlays: true });
  const radar = new URL("/lite/", base);
  radar.hash = "goto=KTLX%2C-97.2778%2C35.3331%2C8%2CVEL";
  await page.goto(radar.href, { waitUntil: "domcontentloaded" });
  await page.waitForFunction(() => location.pathname === "/lite/" &&
    /\d+\/\d+/.test(document.querySelector("#time")?.textContent), { timeout: 15000 });
  assert.equal(new URL(page.url()).pathname, "/lite/", "An explicit Lite bookmark should keep working");
  assert.deepEqual(requests.filter(path => /\/dist\/(hookecho[_-]|decode-)|\/sw\.js/.test(path)),
    [], "even a speculative full-engine preload is too expensive");
  assert.equal(await page.$eval("#site", el => el.value), "KTLX");
  assert.equal(await page.$eval("#vel", el => el.getAttribute("aria-pressed")), "true");
  assert.equal(new URL(page.url()).searchParams.get("zoom"), "8");
  assert(await page.$eval("#radar", canvas => {
    const { width, height } = canvas;
    const data = canvas.getContext("2d").getImageData(0, 0, width, height).data;
    return width * height <= 1024 * 1024 && data.some((value, i) => i % 4 === 3 && value);
  }), "expected a bounded, painted 2D canvas");
  assert(await page.$eval("#view", view => {
    const rect = view.getBoundingClientRect();
    return rect.height >= view.parentNode.clientHeight - 2 && rect.width >= view.parentNode.clientWidth - 2;
  }), "the bounded map should still fill a portrait display");
  assert.equal(await page.evaluate(() => globalThis.__testWakeRequests), 1);
  await page.evaluate(() => {
    globalThis.__testReleaseWakeLock();
    document.dispatchEvent(new Event("visibilitychange"));
  });
  assert.equal(await page.evaluate(() => globalThis.__testWakeRequests), 2);

  const embed = new URL("/lite/?embed#goto=KFWS,-97.3031,32.5731,8", base);
  await page.goto(embed.href, { waitUntil: "domcontentloaded" });
  await page.waitForFunction(() => document.querySelector("#site")?.value === "KFWS", { timeout: 10000 });
  assert.equal(await page.$eval("#bar", el => getComputedStyle(el).display), "none");
  assert(!new URL(page.url()).search.includes("-97.3031"), "coordinates must stay out of the query");
  await page.waitForFunction(() => /\d+\/\d+/.test(document.querySelector("#time")?.textContent));
  await page.setViewport({ width: 640, height: 400, hasTouch: true });
  await page.waitForFunction(() => document.querySelector("#radar")?.width === 640, { timeout: 3000 });
  await page.reload({ waitUntil: "domcontentloaded" });
  await page.waitForFunction(() => document.querySelector("#site")?.value === "KFWS", { timeout: 10000 });
  assert.equal(await page.evaluate(() => globalThis.__testWakeRequests), 1);
  const archive = new URL("/lite/#goto=KTLX,-97.3,35.3,9,2013-05-20T20:38:33Z", base);
  await page.goto(archive.href, { waitUntil: "domcontentloaded" });
  await page.waitForSelector("#viewer-choice:not([hidden])", { timeout: 10000 });
  const full = new URL(await page.$eval("#open-full", link => link.href));
  assert.equal(full.hash, archive.hash);
  assert.equal(full.searchParams.get("full"), "1");
  assert(!requests.some(path => path.includes("hookecho_bg") || path.includes("decode-worker")));
  console.log("Explicit Lite bookmarks still work");
}

export async function checkEmbeddedRadar(page, base) {
  const embed = new URL("/?embed#goto=KFWS,-97.3031,32.5731,8", base);
  await page.evaluate(src => {
    const frame = document.createElement("iframe");
    frame.src = src;
    frame.width = 540;
    frame.height = 480;
    document.body.replaceChildren(frame);
  }, embed.href);
  const frame = await (await page.waitForSelector("iframe")).contentFrame();
  await frame.waitForFunction(() => document.querySelector("#hookecho")?.width > 0 &&
    !document.getElementById("boot"), { timeout: 60000 });
  assert.equal(new URL(frame.url()).pathname, "/");
  assert.equal(await frame.evaluate(() => globalThis.__testWakeRequests), 0, "top-level page owns the lock");
  await page.$eval("iframe", element => { element.height = 760; });
  await frame.waitForFunction(() => document.querySelector("#hookecho").height === 760);
  console.log("Family Hub embedded full radar booted and resized");
}
