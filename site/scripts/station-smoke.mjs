import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { setTimeout as wait } from "node:timers/promises";
import { chromium } from "playwright";

const base = "http://127.0.0.1:4324";
const server = spawn("npm", ["run", "dev", "--", "--host", "127.0.0.1", "--port", "4324"], { stdio: "ignore" });
const gif = Buffer.from("R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7", "base64");
let browser;
try {
  let ready = false;
  for (let i = 0; i < 60; i++) {
    try { if ((await fetch(`${base}/radar/kfws/`)).ok) { ready = true; break; } } catch {}
    await wait(250);
  }
  assert.ok(ready, "Astro preview did not start");
  browser = await chromium.launch({ executablePath: existsSync("/usr/bin/chromium") ? "/usr/bin/chromium" : undefined, args: ["--no-sandbox"] });
  const page = await browser.newPage();
  page.setDefaultTimeout(6000);
  const now = new Date("2026-11-30T15:00:00Z");
  await page.clock.install({ time: now });
  let originRestored = false;
  await page.route("https://img.hookecho.io/**", (route) => route.fulfill(originRestored
    ? { contentType: "image/gif", body: gif }
    : { status: 530 }));
  await page.route("https://radar.weather.gov/ridge/standard/**", (route) => route.fulfill({ contentType: "image/gif", body: gif }));
  let requests = 0;
  await page.route("https://api.weather.gov/alerts/active?point=*", (route) => {
    requests++;
    if (requests > 1) return route.fulfill({ status: 503 });
    return route.fulfill({ json: { features: [
      { properties: { status: "Actual", event: "Wind Advisory", areaDesc: "Tarrant", expires: "2026-11-30T15:01:00Z", ends: "2026-11-30T15:09:00Z" } },
      { properties: { status: "Actual", event: "Flood Warning", expires: "2026-11-30T15:09:00Z", ends: "2026-11-30T15:00:00Z" } },
    ] } });
  });

  await page.goto(`${base}/radar/kfws/`);
  await page.getByText("KFWS reflectivity still from the National Weather Service.").waitFor();
  assert.match(await page.locator(".mosaic img").getAttribute("src"), /KFWS_0\.gif/);
  await page.getByRole("button", { name: "Velocity", exact: true }).click();
  await page.locator("figcaption").getByText(/velocity.*unavailable/i).waitFor();
  assert.equal(await page.locator(".mosaic img").isVisible(), false);
  assert.equal(await page.getByRole("link", { name: "Open KFWS in HookEcho" }).isVisible(), true);
  await page.getByRole("button", { name: "Reflectivity", exact: true }).click();
  await page.getByText("KFWS reflectivity still from the National Weather Service.").waitFor();
  await page.getByRole("button", { name: /Play the last half hour/ }).click();
  await page.getByText("KFWS reflectivity loop from the National Weather Service.").waitFor();
  assert.match(await page.locator(".mosaic img").getAttribute("src"), /KFWS_loop\.gif/);

  await page.getByText(/1 active alert at this radar/).waitFor();
  assert.match(await page.locator(".warnings").textContent(), /1 advisory/);
  assert.equal(await page.getByText("Flood Warning", { exact: true }).count(), 0);
  await page.clock.fastForward(61_000);
  await page.getByText("0 active alerts at this radar").waitFor();
  assert.equal(await page.locator(".warnlist").isVisible(), false);
  await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await page.getByText(/Alert feed unavailable/).waitFor();
  assert.equal(requests, 2);

  originRestored = true;
  await page.clock.fastForward(5 * 60_000);
  await page.getByText("KFWS base reflectivity, the last half hour, rendered by HookEcho.").waitFor();
  assert.match(await page.locator(".mosaic img").getAttribute("src"), /img\.hookecho\.io\/loop\.gif/);

  originRestored = false;
  await page.goto(`${base}/radar/tdjt/`);
  await page.locator("figcaption").getByText(/reflectivity.*unavailable/i).waitFor();
  assert.equal(await page.locator(".mosaic img").isVisible(), false);
  assert.equal(await page.getByRole("link", { name: "Open TDJT in HookEcho" }).isVisible(), true);

  await page.goto(`${base}/privacy/`, { waitUntil: "domcontentloaded" });
  await page.getByText(/browser app.*weather feeds through HookEcho’s proxy/i).waitFor();
  await page.getByText(/forwards[\s\S]*OpenStreetMap’s Nominatim/i).waitFor();
  await page.goto(base, { waitUntil: "domcontentloaded" });
  assert.match(await page.locator("#search-privacy").textContent(), /OpenStreetMap/);
  assert.equal(await page.locator("#weather-search").getAttribute("aria-describedby"), "search-privacy");
  console.log("Station image fallbacks, alert classification and expiry, and location disclosures passed");
} finally {
  await browser?.close();
  server.kill();
}
