const assert = require("node:assert/strict");
const fs = require("node:fs");
const puppeteer = require("puppeteer-core");

async function main() {
  const campaign = JSON.parse(fs.readFileSync(process.argv[2], "utf8"));
  const url = new URL(campaign.link);
  assert.equal(url.origin, "https://app.hookecho.io");
  assert(url.hash.startsWith("#goto="));
  const at = url.hash.slice(6).split(",")[4];
  assert(Number.isFinite(Date.parse(at)), "missing archive time");
  const browser = await puppeteer.launch({
    executablePath: process.env.CHROME_BIN || "/usr/bin/google-chrome",
    args: ["--no-sandbox", "--enable-unsafe-swiftshader", "--use-gl=angle", "--use-angle=swiftshader"],
  });
  try {
    const page = await browser.newPage();
    await page.setViewport({width: 430, height: 932, isMobile: true, hasTouch: true});
    await page.setBypassServiceWorker(true);
    await page.evaluateOnNewDocument(() => {
      Object.defineProperty(navigator, "gpu", {value: undefined});
      localStorage.setItem("hookecho-settings", JSON.stringify({
        setup_done: true, seeded_workspaces: true, radar_workspace: true,
        reduce_motion: true, live_loop_frames: 1,
      }));
    });
    await page.goto(url.href, {waitUntil: "domcontentloaded", timeout: 60000});
    await page.waitForFunction(() => !document.getElementById("boot"), {timeout: 60000});
    const match = await page.waitForFunction((station, requested) => {
      const session = JSON.parse(localStorage.getItem("hookecho.recovery.v1"))?.session;
      const time = session?.panes[0]?.time;
      return session?.workspace.panes[0]?.site === station &&
        Math.abs(Date.parse(time) - Date.parse(requested)) < 12 * 60000 && time;
    }, {timeout: 90000}, campaign.station, at);
    console.log(`${campaign.station} loaded archive scan ${await match.jsonValue()} for ${at}`);
  } finally {
    await browser.close();
  }
}

main().catch(error => {
  console.error(error.message);
  process.exitCode = 1;
});
