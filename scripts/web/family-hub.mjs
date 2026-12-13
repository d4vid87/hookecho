// Lite stays available to people who explicitly bookmark /lite/. Normal and
// embedded radar URLs must start the full WebGL viewer (see smoke.mjs).
import assert from "node:assert/strict";
import { fixtureRadar } from "./fixtures/radar.mjs";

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
