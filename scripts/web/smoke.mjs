// Load the built browser bundle in a real headless browser and fail if it does not come up.
//
// `cargo check --target wasm32` cannot see a runtime panic — which is how 0.6.0 shipped a web
// build that compiled and then died on its first `Instant::now()`. This is the cheapest thing
// that would have caught it: serve web/, open it, wait for index.html's own success signal (the
// #boot overlay is removed only after `start()` resolves), and treat any page error, wasm panic,
// or console error as a failure.
//
// ponytail: no test framework, no screenshot diffing — this answers one question, "does it
// boot", and the golden-image test already covers what the pipeline draws.
import puppeteer from "puppeteer";
import { checkExplicitLite, checkEmbeddedRadar, checkFamilyHubZoom, checkRF27Bookmark } from "./family-hub.mjs";

const args = process.argv.slice(2);
// Only meaningful against a deployed origin, where `/proxy/` is real and volumes actually arrive.
const expectLoop = args.includes("--expect-loop");
const lightweight = args.includes("--lightweight");
const webgl = args.includes("--webgl");
const familyHub = args.includes("--family-hub");
const url = args.find((a) => !a.startsWith("--")) ?? "http://127.0.0.1:8080/";
const errors = [];

// A boot that takes minutes is a regression even though it eventually succeeds. Generous because
// this is SwiftShader on a shared runner — a healthy boot is 10–20 s, and real breakage is minutes.
const BOOT_BUDGET_MS = 45_000;

const browser = await puppeteer.launch({
  headless: true,
  // CI runners have no GPU: SwiftShader is the WebGL2 implementation, and recent Chrome hides it
  // behind this flag. Without it the canvas never gets a context and the app fails for a reason
  // that has nothing to do with our code.
  args: [
    "--no-sandbox",
    "--enable-unsafe-swiftshader",
    "--use-gl=angle",
    "--use-angle=swiftshader",
  ],
});
const page = await browser.newPage();
async function emulateFamilyHub(page) {
  await page.setUserAgent("Mozilla/5.0 (Linux; Tizen; SAMSUNG Family Hub 11) AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/1.0 Chrome/130.0.6723.116 Mobile Safari/537.36");
  await page.evaluateOnNewDocument(() => {
    globalThis.__testWakeRequests = 0;
    // Family Hub must still boot when these newer browser conveniences are absent.
    Object.defineProperty(AbortSignal, "timeout", { configurable: true, value: undefined });
    Object.defineProperty(WebAssembly, "compileStreaming", { configurable: true, value: undefined });
    let release;
    Object.defineProperty(navigator, "wakeLock", {
      configurable: true,
      value: { request: async (type) => {
        if (type !== "screen") throw new Error(`Unexpected wake lock: ${type}`);
        globalThis.__testWakeRequests++;
        return { release: async () => release?.(), addEventListener: (event, callback) => { if (event === "release") release = callback; } };
      } },
    });
    globalThis.__testReleaseWakeLock = () => release?.();
  });
  page.on("request", (request) => {
    if (request.url().includes("/voice/amy-medium")) errors.push("Family Hub fetched the voice model during radar startup");
  });
}
const target = new URL(url);
if (familyHub) {
  const host = await browser.newPage();
  host.on("pageerror", e => errors.push(`Family Hub: ${e.message}`));
  try {
    await emulateFamilyHub(host);
    await checkExplicitLite(host, url);
    await checkEmbeddedRadar(host, url);
    await checkRF27Bookmark(host, url);
  } catch (e) {
    errors.push(`Family Hub: ${e.message}`);
  } finally {
    await host.close();
  }
  // A fridge must get the full engine on the normal public URL, with no opt-in.
  await emulateFamilyHub(page);
  await page.setViewport({ width: 1080, height: 1840, hasTouch: true });
  // A station link starts both viewer builds on the map, past the first-run dialog.
  target.hash ||= "goto=KTLX,-97.2778,35.3331,9";
  await page.evaluateOnNewDocument(() => { globalThis.__hookechoMapTraceEnabled = true; });
}
if (webgl) {
  // Exercise the fallback used by browsers without WebGPU, including uniform alignment rules.
  await page.evaluateOnNewDocument(() => {
    Object.defineProperty(navigator, "gpu", { value: undefined });
  });
}
page.on("pageerror", (e) => errors.push(`page error: ${e.message}`));
let loopStarted = false;
let gpuBackend = "";
page.on("console", (m) => {
  const text = m.text();
  if (text.includes("gpu: ")) gpuBackend = text;
  // A Rust panic reaches the console as a warning or a log depending on the panic hook.
  if (/panicked at|RuntimeError: unreachable/.test(text)) errors.push(`panic: ${text}`);
  // A feed whose body does not parse is either a shape change upstream or a bug here, and both
  // want a red build. It is not the same thing as a feed being *unreachable*, which is expected
  // against a local server with no `/proxy/` and is why this is narrower than "any warning".
  //
  // Deliberately not caught: `upstream error: …`, which is a service having a bad day and says so
  // in its own words. That distinction is the whole point of the check that produces it — before
  // it existed, an ArcGIS error body reached the parser and read as malformed GeoJSON, and this
  // line would have been failing builds for something no one here could fix.
  if (/geojson parse:|placefile parse:/.test(text)) errors.push(`feed parse: ${text}`);
  // The app logs this once, from `sync_timeline`, when the opening loop starts playing.
  if (/loop: playing \d+\/\d+ frames/.test(text)) {
    loopStarted = true;
    console.log(`(loop) ${text}`);
  }
});

// Distinct radar objects fetched. One is the live frame; a loop needs the tail behind it, and
// counting URLs rather than requests keeps a retry from reading as progress.
const volumes = new Set();
page.on("request", (r) => {
  const u = r.url();
  const level2 = /unidata-nexrad-level2\.s3\.amazonaws\.com/.test(u) && !u.includes("list-type=");
  const level3 = /unidata-nexrad-level3\.s3\.amazonaws\.com\/[A-Z0-9]{3}_(N0B|N0G)_\d/.test(u);
  if (level2 || (lightweight && level3)) {
    volumes.add(u);
  }
});
// Failed data fetches are not a failure: a static file server has no `/proxy/…`, and the app is
// supposed to survive a feed being unreachable. Only the app's own crashes count.
page.on("requestfailed", (r) => console.log(`(offline, ignored) ${r.url()}`));

let ok = true;
const startedAt = Date.now();
try {
  // `domcontentloaded`, not `load`: the boot script is a module with top-level await, so `load`
  // does not fire until the app has already started — waiting for it would fold the entire boot
  // into `goto` and leave the budget below measuring nothing.
  await page.goto(target.href, { waitUntil: "domcontentloaded", timeout: 60_000 });
  // index.html removes #boot only once init() and start() have both resolved; if start throws it
  // rewrites the overlay instead, so this waits for the one unambiguous success signal.
  await page.waitForFunction(() => !document.getElementById("boot"), { timeout: 90_000 });
  const bootMs = Date.now() - startedAt;
  console.log(`web smoke: booted in ${(bootMs / 1000).toFixed(1)}s`);
  if (bootMs > BOOT_BUDGET_MS) {
    errors.push(`boot took ${(bootMs / 1000).toFixed(1)}s, over the ${BOOT_BUDGET_MS / 1000}s budget`);
  }
  const size = await page.$eval("#hookecho", (c) => [c.width, c.height]);
  if (!size[0] || !size[1]) {
    errors.push(`canvas has no backing store: ${size.join("x")}`);
  }
  if (familyHub && !gpuBackend.includes("Gl")) {
    errors.push(`Family Hub did not select WebGL2: ${gpuBackend || "no GPU log"}`);
  }
  if (familyHub) {
    if (new URL(page.url()).pathname !== "/" || !await page.evaluate(() => window.hookechoFamilyHub)) {
      errors.push("Family Hub did not start the full radar by default");
    }
    const firstWakeRequest = await page.evaluate(() => globalThis.__testWakeRequests);
    if (firstWakeRequest !== 1) errors.push(`Family Hub wake lock requests at boot: ${firstWakeRequest}`);
    await page.evaluate(() => globalThis.__testReleaseWakeLock());
    // A lost lock must recover even if the display is unattended and visibility never changes.
    await page.waitForFunction(() => globalThis.__testWakeRequests === 2 &&
      document.documentElement.dataset.screenWake === "held", { timeout: 8000 });
    await page.evaluate(() => {
      globalThis.__testReleaseWakeLock();
      document.dispatchEvent(new Event("visibilitychange"));
      window.dispatchEvent(new Event("focus"));
    });
    const resumed = await page.evaluate(() => globalThis.__testWakeRequests);
    if (resumed !== 3) errors.push(`Family Hub wake lock requests after resume: ${resumed}`);
    console.log("Family Hub opened full WebGL radar and recovered the screen lock");
    await checkFamilyHubZoom(page);
  }

  if (expectLoop) {
    // The demo is supposed to open *playing* the last few volumes. Both halves are checked: the
    // app said it started a loop, and the frames behind the live one were really fetched.
    const minimumFrames = lightweight ? 2 : 3;
    const deadline = Date.now() + 120_000;
    while (Date.now() < deadline && !(loopStarted && volumes.size >= minimumFrames)) {
      await new Promise((r) => setTimeout(r, 1_000));
    }
    if (!loopStarted) errors.push("the loop never started playing");
    if (volumes.size < minimumFrames) {
      errors.push(`only ${volumes.size} radar objects fetched, expected at least ${minimumFrames}`);
    }
  }
} catch (e) {
  const boot = await page.$eval("#boot", (el) => el.textContent).catch(() => null);
  errors.push(`did not start: ${e.message}${boot ? ` — overlay says: ${boot}` : ""}`);
}

if (errors.length) {
  ok = false;
  for (const e of errors) console.error(`::error::${e}`);
}
await browser.close();
console.log(ok ? "web smoke: the app booted" : "web smoke: FAILED");
process.exit(ok ? 0 : 1);
