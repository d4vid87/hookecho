// Check touch dragging and saved geometry on a phone.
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
const selector = ".rr-phone-edit button.rr-start";
try {
  await installUiTargets(page);
  await page.setBypassServiceWorker(true);
  await page.setViewport({ width: 393, height: 852, isMobile: true, hasTouch: true });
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
  await page.waitForSelector(selector, { visible: true });
  await page.tap(selector);
  const tab = '.flexlayout__tab_button[aria-label="Playback"]';
  const box = async (selector) => (await page.waitForSelector(selector, { visible: true })).boundingBox();
  const bar = await box(tab);
  const map = await box(".rd-map");
  assert(bar.y > map.y);
  const x = bar.x + 22, y = bar.y + bar.height / 2;
  const finger = await page.touchscreen.touchStart(x, y);
  for (let i = 1; i <= 12; i++) {
    await finger.move(x + (map.x + map.width / 2 - x) * i / 12, y + (map.y + 30 - y) * i / 12);
  }
  await finger.end();
  const moved = () => page.waitForFunction((s) =>
    document.querySelector(s)?.getBoundingClientRect().top < document.querySelector(".rd-map")?.getBoundingClientRect().top,
    { timeout: 5000 }, tab);
  await moved();
  await page.waitForSelector(".rr-dragging-tab", { hidden: true });
  await page.tap(".rd-finish");
  await page.waitForSelector(".rd-edit");
  await page.evaluate((hash)=>history.replaceState(null,"",location.search+hash),scene);
  await page.reload();
  await page.waitForSelector(".rd-edit");
  await moved();
  await page.waitForSelector(".rr-dragging-tab", { hidden: true });
  const station = '.flexlayout__tab_button[aria-label="Station"]';
  await page.tap(station);
  await page.tap('.rd-layout [aria-label="Search tools and products"]');
  await page.waitForSelector('dialog[aria-label="All tools"][open] input', { visible: true, timeout: 4000 });
  await page.tap('.rd-search [aria-label="Close"]');
  await page.waitForSelector(".rd-search", { hidden: true, timeout: 4000 });
  const replay = "header :is(.rd-date, .rd-archive)";
  await page.waitForSelector(replay, { visible: true });
  await page.tap(replay);
  const panel = '.rd-region[data-panel="Replay panel"]';
  const archive = await box(panel);
  const storm = await targetPoint(page, "Replay Rolling Fork, 2023");
  assert.ok(storm.y > archive.y && storm.y < archive.y + archive.height);
  await page.touchscreen.tap(storm.x, storm.y);
  await page.waitForSelector(panel, { hidden: true, timeout: 5000 });
  await page.tap(".rd-edit");
  await page.waitForSelector(".rd-done");
  await page.tap(".rd-done");
  await page.waitForSelector(".rd-edit");
  await page.tap(".rd-templates");
  const picker = await box(".rt-compact");
  assert.ok(picker.x >= 0 && picker.x + picker.width <= 393 && picker.y + picker.height <= 852);
  await page.tap('[data-template="wide"]');
  await page.waitForSelector('[data-template-id="wide"][data-mode="use"]');
  await page.tap(".rd-templates");
  await page.waitForSelector('[data-template="wide"][aria-pressed="true"] .rt-check');
  await page.waitForSelector(".rt-full-map");
  await page.tap(".rt-full-map");
  await page.waitForSelector(selector, { visible: true });
  assert.deepEqual(errors, []);
  console.log("Touch tab docking, persistence and return to Midnight passed");
} finally {
  await browser.close();
}
