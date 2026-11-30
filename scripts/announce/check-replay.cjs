const assert = require("node:assert/strict");
const fs = require("node:fs");
const puppeteer = require("puppeteer-core");

async function main() {
  const campaign = JSON.parse(fs.readFileSync(process.argv[2], "utf8"));
  const url = new URL(campaign.link);
  assert.equal(url.origin, "https://app.hookecho.io");
  assert(url.hash.startsWith("#goto="));
  const [, , , , at, product] = url.hash.slice(6).split(",");
  const moment = {REF: "Reflectivity", VEL: "Velocity", CC: "CorrelationCoefficient"}[product];
  assert(moment, "missing explicit archive product");
  assert(Number.isFinite(Date.parse(at)), "missing archive time");
  const browser = await puppeteer.launch({
    executablePath: process.env.CHROME_BIN || "/usr/bin/google-chrome",
    args: ["--no-sandbox", "--enable-unsafe-swiftshader", "--use-gl=angle", "--use-angle=swiftshader"],
  });
  try {
    const page = await browser.newPage();
    const screenshot = process.argv[3];
    await page.setViewport(screenshot
      ? {width: 1440, height: 900}
      : {width: 430, height: 932, isMobile: true, hasTouch: true});
    await page.setBypassServiceWorker(true);
    await page.evaluateOnNewDocument(() => {
      Object.defineProperty(navigator, "gpu", {value: undefined});
      localStorage.setItem("hookecho-settings", JSON.stringify({
        setup_done: true, seeded_workspaces: true, radar_workspace: true,
        reduce_motion: true, live_loop_frames: 10, show_warning_summary: false,
        overlays_on: ["Alerts", "RadarSites"],
      }));
    });
    await page.goto(url.href, {waitUntil: "domcontentloaded", timeout: 60000});
    await page.waitForFunction(() => !document.getElementById("boot"), {timeout: 60000});
    await page.evaluate(async () => {
      const glue = performance.getEntriesByType("resource").find(entry =>
        /\/dist\/hookecho-[a-f0-9]+\.js$/.test(new URL(entry.name).pathname))?.name;
      if (!glue) throw new Error("HookEcho web glue not found");
      const {radar_trace} = await import(glue);
      globalThis.educationRadarTrace = () => JSON.parse(radar_trace());
    });
    const frame = await page.waitForFunction((station, requested, moment) => {
      const session = JSON.parse(localStorage.getItem("hookecho.recovery.v1"))?.session;
      if (session?.panes[0]?.following !== false) return false;
      const history = educationRadarTrace();
      const lastPaint = history.findLast(event => event.stage === "paint_recorded" && event.details.pane === 0);
      if (!lastPaint) return false;
      const upload = history.find(event => event.stage === "upload_requested" && event.details.token === lastPaint.details.token);
      const data = upload?.details;
      const time = data?.display_time || data?.volume_reference_time;
      return data?.site === station && data?.moment === moment &&
        Math.abs(Date.parse(time) - Date.parse(requested)) < 12 * 60000 && time;
    }, {timeout: 110000}, campaign.station, at, moment);
    if (screenshot) {
      await page.evaluate(() => document.getElementById("dismiss-install")?.click());
      await page.mouse.move(1435, 700);
      await page.screenshot({path: screenshot});
    }
    console.log(`${campaign.station} painted archive scan ${await frame.jsonValue()} for ${at}`);
  } finally {
    await browser.close();
  }
}

main().catch(error => {
  console.error(error.message);
  process.exitCode = 1;
});
