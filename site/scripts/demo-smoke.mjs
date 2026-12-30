import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { spawn } from "node:child_process";
import { setTimeout as wait } from "node:timers/promises";
import { chromium } from "playwright";

const url = "http://127.0.0.1:4323";
const server = spawn("npm", ["run", "dev", "--", "--host", "127.0.0.1", "--port", "4323"], { stdio: "ignore" });
let browser;
try {
  let ready = false;
  for (let i = 0; i < 60; i++) {
    try { if ((await fetch(url)).ok) { ready = true; break; } } catch {}
    await wait(250);
  }
  assert.ok(ready, "Astro preview did not start");
  browser = await chromium.launch({ executablePath: existsSync("/usr/bin/chromium") ? "/usr/bin/chromium" : undefined, args: ["--no-sandbox"] });

  // Follow the site's real redirect without contacting the public app.
  const entry = await browser.newPage();
  await entry.route("https://app.hookecho.io/**", route => route.fulfill({ contentType: "text/html", body: "<title>App</title>" }));
  for (const hash of ["", "#goto=KFWS,-96.85,32.85,9", "#scene=example"]) {
    await entry.goto(url + "/" + hash, { waitUntil: "commit" });
    await entry.waitForURL("https://app.hookecho.io/?setup" + hash);
    assert.equal(entry.url(), "https://app.hookecho.io/?setup" + hash);
  }
  await entry.close();
  const fallback = await browser.newPage({ javaScriptEnabled: false });
  await fallback.goto(url);
  assert.equal(await fallback.locator("h1").textContent(), "Welcome to HOOKECHO");
  assert.ok(await fallback.locator("h1").isVisible());
  assert.equal(await fallback.locator('a[target="_blank"]').getAttribute("href"),"https://github.com/d4vid87/hookecho");
  await fallback.close();

  // The interactive analyst demo remains available in the design gallery.
  const demo = url + "/designs/nocturne/";
  const desktop = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await desktop.goto(demo);
  await desktop.locator('[data-mode="analyst"]').click();
  assert.equal(await desktop.locator('[data-mode="analyst"]').getAttribute("aria-pressed"), "true");
  assert.ok(await desktop.locator('[data-stage="four"]').isVisible());
  await desktop.locator('#analyst [data-action="play"]').click();
  assert.equal(await desktop.locator('#analyst [data-action="play"]').textContent(), "Play");
  await desktop.locator('#analyst [data-action="replay"]').click();
  await desktop.waitForFunction(() => document.querySelector('#analyst [data-action="play"]')?.textContent === "Pause");
  assert.equal(await desktop.locator('#analyst [data-action="play"]').textContent(), "Pause");
  await desktop.locator('#analyst [data-action="play"]').click();
  await desktop.locator('[data-stage="four"] video').evaluate((video) => {
    video.currentTime = 2;
    video.dispatchEvent(new Event("timeupdate"));
  });
  await desktop.locator('[data-mode="radar"]').focus();
  await desktop.keyboard.press("Enter");
  assert.ok(await desktop.locator('[data-stage="single"]').isVisible());
  await desktop.locator('#analyst [data-action="play"]').click();
  await desktop.waitForFunction(() => document.querySelector('[data-stage="single"] video')?.currentTime > 1.7);
  await desktop.locator('#analyst [data-action="play"]').click();
  for (const [label, poster] of [
    ["Radar controls", "hookecho-radar-controls.webp"], ["Warnings", "hookecho-warning.webp"],
    ["National Overview", "hookecho-national.webp"], ["Storm Prediction Center", "hookecho-spc-outlook.webp"],
    ["Linked Analysis", "hookecho-analysis.webp"], ["Find a location", "hookecho-mobile-location.webp"],
    ["Display settings", "hookecho-controls-display.webp"],
    ["Radar playback", "hookecho-controls-playback.webp"],
  ]) {
    const choice = desktop.locator("[data-feature-showcase]").getByRole("button", { name: new RegExp("^"+label) });
    await choice.click();
    assert.equal(await choice.getAttribute("aria-pressed"), "true");
    assert.ok((await desktop.locator('[data-feature-image]').getAttribute("src")).includes(poster));
    await desktop.locator('[data-feature-image]').evaluate(image => image.decode());
  }
  const phone = desktop.locator('.guided-media.phone');
  await phone.scrollIntoViewIfNeeded();
  await phone.locator('.guided-frame img').evaluate(image => image.decode());
  await desktop.waitForFunction(() => document.querySelector('.phone .guided-frame video')?.currentTime > 0);
  await phone.locator('[data-action="toggle"]').click();
  assert.ok(await phone.locator('.guided-frame video').evaluate(video => video.paused));
  assert.equal(await desktop.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
  await desktop.close();

  const mobile = await browser.newPage({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });
  await mobile.goto(demo);
  await mobile.locator('[data-mode="analyst"]').click();
  await mobile.locator('[data-product="1"]').click();
  assert.ok(await mobile.locator('[data-product-frame="1"]').isVisible());
  const stage = mobile.locator('[data-stage="mobile"]');
  const box = await stage.boundingBox();
  await mobile.evaluate(({ x, y }) => {
    const target = document.querySelector('[data-stage="mobile"]');
    target.dispatchEvent(new TouchEvent("touchstart", { changedTouches: [new Touch({ identifier: 1, target, clientX: x + 200, clientY: y + 100 })] }));
    target.dispatchEvent(new TouchEvent("touchend", { changedTouches: [new Touch({ identifier: 1, target, clientX: x + 100, clientY: y + 100 })] }));
  }, { x: box.x, y: box.y });
  assert.ok(await mobile.locator('[data-product-frame="2"]').isVisible());
  assert.equal(await mobile.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
  await mobile.close();

  const reduced = await browser.newPage({ viewport: { width: 390, height: 844 }, reducedMotion: "reduce" });
  await reduced.goto(demo);
  await reduced.locator('[data-mode="analyst"]').click();
  await reduced.locator('[data-product-frame="0"] img').scrollIntoViewIfNeeded();
  await reduced.waitForFunction(() => document.querySelector('[data-product-frame="0"] img').naturalWidth > 0);
  assert.ok(await reduced.locator('[data-product-frame="0"] img').isVisible());
  assert.ok(!(await reduced.locator('[data-product-frame="0"] video').isVisible()));
  await reduced.close();

  const noScript = await browser.newPage({ javaScriptEnabled: false });
  await noScript.goto(demo);
  assert.ok(await noScript.locator('[data-stage="single"] noscript img').isVisible());
  await noScript.close();

  const failedMedia = await browser.newPage();
  await failedMedia.route(/moore-2013-.*\.mp4/, (route) => route.abort());
  await failedMedia.goto(demo);
  await failedMedia.locator('[data-mode="analyst"]').click();
  await failedMedia.locator('[data-stage="four"] img').scrollIntoViewIfNeeded();
  await failedMedia.waitForFunction(() => document.querySelector('[data-stage="four"] img').naturalWidth > 0);
  assert.ok(await failedMedia.locator('[data-stage="four"] img').isVisible());
  await failedMedia.close();
  console.log("Analyst demo smoke check passed");
} finally {
  await browser?.close();
  server.kill("SIGTERM");
}
