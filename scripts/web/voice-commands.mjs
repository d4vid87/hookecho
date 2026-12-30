// Exercise the real TinyASR worker, browser audio graph and Rust review gate.
// Chromium substitutes a synthetic voice clip. No physical microphone opens.
// With a local WAV argument, exercise the actual Dallas archive instead of a single sweep.
import assert from "node:assert/strict";
import { realpath } from "node:fs/promises";
import puppeteer from "puppeteer";
import { fixtureRadar } from "./fixtures/radar.mjs";
import { volumePacket } from "./fixtures/volume.mjs";
import { installUiTargets, clickTarget } from "./fixtures/ui.mjs";

const url = new URL(process.env.HOOKECHO_BASE_URL || "http://127.0.0.1:8765/");
assert(["localhost", "127.0.0.1"].includes(url.hostname));
url.searchParams.set("dock", "station");
const dallas = !!process.argv[2];
const station = "KFWS";
url.hash = dallas
  ? "goto=KFWS,-96.85,32.85,9,2019-10-21T02:28:27Z"
  : "goto=KFWS,-96.85,32.85,9,2026-11-03T02:15:29Z";
const clip = await realpath(process.argv[2] ?? new URL("./fixtures/show-storm-relative-velocity.wav", import.meta.url));
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_BIN || puppeteer.executablePath(),
  args: [
    ...(process.env.CI ? ["--no-sandbox"] : []),
    "--enable-unsafe-swiftshader",
    "--ignore-gpu-blocklist",
    "--use-fake-device-for-media-stream",
    "--use-file-for-fake-audio-capture=" + clip,
  ],
});
const delay = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
try {
  const page = await browser.newPage();
  const requests = [],
    errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("request", (r) => {
    if (r.url().includes("tinyasr")) requests.push(r.url());
  });
  if (dallas) await installUiTargets(page);
  if (!dallas) await fixtureRadar(page, {
    fixturePath: new URL("../../crates/wxdata/tests/data/kfws-velocity-sweep.bin", import.meta.url),
    loopFrames: true, emptyOverlays: true, appOrigin: url.origin,
  });
  await page.evaluateOnNewDocument((site) => {
    if (window !== window.top || window.location.protocol !== "http:") return;
    if (!localStorage.getItem("hookecho-settings"))
      localStorage.setItem(
        "hookecho-settings",
        JSON.stringify({
          setup_done: true,
          default_site: site,
          radar_feed: "ArchiveOnly",
          seeded_workspaces: true,
          mute_alerts: true,
        }),
      );
    const capture = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
    window.__micTracks = [];
    navigator.mediaDevices.getUserMedia = async (options) => {
      const stream = await capture(options);
      window.__micTracks.push(...stream.getTracks());
      return stream;
    };
  }, station);
  const stopped = async () =>
    assert(await page.evaluate(() => window.__micTracks.every((t) => t.readyState === "ended")));
  const waitText = async (text) =>
    page.waitForFunction(
      (needle) => document.body.innerText.includes(needle),
      { timeout: 60000 },
      text,
    ).catch(async (error) => {
      console.error("Waiting for", text, await page.evaluate(() => document.body.innerText.slice(0, 650)));
      throw error;
    });
  const action = ".he-actions .yes";
  await page.setViewport({ width: 1468, height: 1050 });
  await page.goto(url.href, { waitUntil: "domcontentloaded" });
  await waitText("Replay paused");
  await page.waitForSelector('[data-template-id="station"] .rd-templates[aria-label*="Station console"]', {
    visible: true,
  });
  await page.waitForSelector('.rd-transport button[title="Previous scan"]:enabled', { timeout: 45000 });
  assert.equal(requests.length, 0);
  // Exercise the same Rust queue with stale, cancelled and unsupported actions.
  // Invalid turns never change radar or persist a marker.
  const responses = await page.evaluate(async () => {
    const glue = performance.getEntriesByType("resource")
      .find((entry) => /\/dist\/hookecho-[a-f0-9]+\.js/.test(entry.name)).name;
    const { radar_dock } = await import(glue);
    const events = [
      [951, "begin"], [951, "apply"],
      [952, "begin"], [952, "heard:station:keffws"],
      [953, "begin"], [953, "heard:play"], [953, "cancel"], [953, "apply"],
      [954, "begin"], [954, "heard:next"], [953, "apply"], [954, "cancel"],
      [955, "begin"], [955, "heard:settings"],
      [956, "begin"], [956, "heard:station:kfws"], [956, "cancel"],
      [957, "begin"], [957, "heard:product:UNKNOWN"],
      [958, "begin"], [957, "heard:product:VEL"], [958, "cancel"],
      [959, "begin"], [959, "heard:product:VEL"], [959, "undo"],
      [960, "begin"], [960, "heard:pause"], [960, "apply"],
    ];
    const received = [];
    const done = new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(Error("Voice queue did not drain")), 12000);
      const result = ({ detail }) => {
        received.push(detail.state);
        if (received.length === events.length) {
          clearTimeout(timer);
          window.removeEventListener("hookecho-voice", result);
          resolve(received);
        }
      };
      window.addEventListener("hookecho-voice", result);
    });
    for (const [id, key] of events) radar_dock("voice:" + key, id);
    return done;
  });
  assert.deepEqual(responses, [
    "started", "error", "started", "error",
    "started", "review", "closed", "error",
    "started", "review", "error", "closed",
    "started", "error", "started", "review", "closed",
    "started", "error", "started", "error", "closed",
    "started", "undo", "done", "started", "review", "done",
  ]);
  await waitText("Replay paused");
  await waitText("REF · dBZ");
  assert.equal(await page.$eval(".he-talk", (b) => b.getAttribute("aria-keyshortcuts")), "M");
  await page.evaluate(() => {
    const input = document.createElement("input");
    input.id = "voice-test-input";
    document.body.append(input);
    input.focus();
  });
  await page.keyboard.press("m");
  assert.equal(await page.$eval("#voice-test-input", (el) => el.value), "m");
  await page.$eval("#voice-test-input", (el) => el.remove());
  await page.keyboard.down("Shift");
  await page.keyboard.press("m");
  await page.keyboard.up("Shift");
  assert.equal(await page.$(".he-speech"), null);
  await page.keyboard.press("m");
  await waitText("Download English");
  assert.equal(requests.length, 0, "opening Voice must not fetch recognition assets");
  await page.click(action);
  await waitText("Allow microphone");
  assert.equal(await page.evaluate(() => window.__micTracks.length), 0);
  await page.browserContext().overridePermissions(url.origin, []);
  await page.click(action);
  await waitText("Microphone blocked");
  await stopped();
  await page.browserContext().overridePermissions(url.origin, ["microphone"]);
  await page.click(action);
  await waitText("Allow microphone");
  await page.click(action);
  await waitText("Hold to talk");
  await stopped();
  const hold = async (selector = ".he-talk") => {
    // Chromium can reuse the previous fake stream briefly after its last
    // track ends. Let it shut down before starting the clip from the beginning.
    await delay(700);
    const { x, y, width, height } = await (await page.$(selector)).boundingBox();
    await page.mouse.move(x + width / 2, y + height / 2);
    await page.mouse.down();
    await page.waitForSelector(".he-record", { timeout: 5000 });
  };
  // Tap-to-start must release the input and discard speech on focus loss.
  await page.click(".he-actions button:not(.yes)");
  await page.waitForSelector(".he-record");
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  await page.waitForSelector(".he-speech", { hidden: true });
  await stopped();
  await page.click(".he-talk");
  await waitText("Tap to start");
  await hold(action);
  await page.keyboard.press("Escape");
  await page.mouse.up();
  await stopped();
  const switched = async () => {
    await page.waitForSelector(".he-result.undo, .he-result.review, .he-result.error", { timeout: 30000 });
    assert.ok(await page.$(".he-result.undo"), await page.$eval(".he-speech", (el) => el.innerText));
    assert.equal(await page.$(action), null, "products must not require Apply");
    await stopped();
    await waitText(`${station} · REF → SRV`);
    await waitText("SRV · kt");
  };
  await hold();
  await delay(3800);
  await page.mouse.up();
  await switched();
  await page.click(".he-actions button");
  await waitText("REF · dBZ");
  // Start again during the previous confirmation. Escape must discard the turn.
  await delay(700);
  await page.keyboard.down("m");
  await page.waitForSelector(".he-record", { timeout: 5000 });
  await page.keyboard.press("Escape");
  await page.keyboard.up("m");
  await page.waitForSelector(".he-speech", { hidden: true });
  await stopped();
  await delay(700);
  const tracks = () => page.evaluate(() => window.__micTracks.length);
  const before = await tracks();
  await page.keyboard.down("m");
  await page.waitForSelector(".he-record", { timeout: 5000 });
  await page.keyboard.down("m");
  await delay(3800);
  await page.keyboard.up("m");
  await switched();
  assert.equal(await tracks(), before + 1, "key repeat must not open another stream");
  await page.click(".he-actions button");
  await waitText("REF · dBZ");
  await page.keyboard.press("Escape");
  await stopped();
  await checkStormVolume(page);
  await page.setViewport({ width: 390, height: 844 });
  await page.waitForFunction(() => {
    const button = document.querySelector(".he-talk");
    const r = button?.getBoundingClientRect();
    return r && button.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
  });
  // Restart the worker in a fresh page, with networking disabled after radar boots.
  await page.waitForFunction(() => !!navigator.serviceWorker.controller);
  await page.setViewport({ width: 1468, height: 1050 });
  await page.goto("about:blank");
  await page.goto(url.href, { waitUntil: "domcontentloaded" });
  await waitText("Replay paused");
  await page.waitForSelector(".rd-workspace .he-talk");
  await page.setOfflineMode(true);
  // A cached pack and an existing permission grant must work on the first hold
  // after reload. Keep M down to exercise the recording limit without a keyup.
  await page.keyboard.down("m");
  await page.waitForSelector(".he-record", { timeout: 20000 });
  await switched();
  await page.keyboard.up("m");
  await page.keyboard.press("Escape");
  await page.setOfflineMode(false);
  // Simulate a truncated cache entry. It must never be decoded or repaired
  // over the network until the user explicitly chooses to download again.
  await page.evaluate(async () => {
    const cache = await caches.open("voice-tinyasr-0b8ad96c");
    const chunk = (await cache.keys()).find((r) => r.url.endsWith("tzf.gz.part-00"));
    await cache.put(chunk, new Response("truncated"));
  });
  await page.goto("about:blank");
  await page.goto(url.href, { waitUntil: "domcontentloaded" });
  await page.waitForSelector(".rd-workspace .he-talk");
  await page.click(".he-talk");
  await waitText("English pack damaged");
  await waitText("Download English");
  await page.click(action);
  await waitText("Tap to start");
  await stopped();
  await page.click(".he-delete");
  await waitText("English voice pack removed");
  assert.equal(await page.evaluate(() => caches.has("voice-tinyasr-0b8ad96c")), false);
  await page.waitForSelector(".he-speech", { hidden: true });
  await page.click(".he-talk");
  await waitText("Download English");
  await page.keyboard.press("Escape");
  await page.setViewport({ width: 1468, height: 1050 });
  await checkNavigation(page);
  assert.deepEqual(errors, []);
  console.log(
    station, "voice M shortcut, instant products and views, 3D, saved places, WASD, voice, Z/X and Page Up/Down zoom, review, undo, mic release, denial, cancellation, narrow layout, offline recognition, recording limit, repair and removal passed.",
  );
} finally {
  await browser.close();
}

// The offline KFWS fixture contains just one sweep. Substitute only the grid
// worker's two product replies, leaving the packaged host, viewer and ASR intact.
async function openFixtureVolume(page) {
  const first = Date.parse("2026-11-03T02:15:29Z");
  const scan = {
    station, object: "KFWS20261103_021529_V06", map: [-96.85, 32.85], lon: -97.3031, lat: 32.5731,
    first, last: first + 3000, completeMs: first + 3000,
    cuts: [[1, first, first + 1000], [2, first + 2000, first + 3000]],
  };
  const grids = ["ref", "vel"].map((product) => [...volumePacket({ ...scan, product })]);
  await page.evaluate(async ({ station, map, object }, grids) => {
    const decode = window.__decodeVolume;
    window.__decodeVolume = (bytes, kind, ...args) => {
      if (kind !== "measured-volume") return decode(bytes, kind, ...args);
      return Promise.resolve(Uint8Array.from(grids[bytes.at(-1)]));
    };
    await window.__openStormVolume(station, ...map, false, object);
  }, scan, grids);
}

// Exercise the production srcdoc frame with the pack installed on the map
// and a fresh, independently scoped decoder.
async function checkStormVolume(page) {
  if (dallas) {
    await page.click(".rd-projection button:last-child");
    if (!await page.$("#storm-volume")) await clickTarget(page, "Archive storm volume");
  } else await openFixtureVolume(page);
  const frame = await (await page.waitForSelector("#storm-volume iframe")).contentFrame();
  await frame.waitForSelector("#loading[hidden], body.live #refresh:not([hidden]):enabled", { timeout: 95000 });
  assert(await frame.$eval("#loading", (el) => el.hidden), await frame.$eval("#loading", (el) => el.textContent));
  const station = () => frame.$eval("#station", (el) => el.title);
  const scan = await station();
  assert.match(scan, dallas ? /^KFWS20191021/ : /^KFWS20261103/);
  await frame.click('[data-view="top"]');
  assert(await frame.$eval("#scales", (el) => !!el.closest("[hidden]")));
  await frame.click('[data-view="3d"]');
  await frame.waitForSelector("#scales", { visible: true });
  assert.equal(await frame.$eval(".he-talk", (b) => b.getAttribute("aria-keyshortcuts")), "M");
  await frame.evaluate(() => {
    const capture = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
    window.tracks = [];
    navigator.mediaDevices.getUserMedia = async (options) => {
      const stream = await capture(options);
      window.tracks.push(...stream.getTracks());
      return stream;
    };
  });
  // Escape cancels recording without closing the volume or changing the map.
  await page.keyboard.down("m");
  await frame.waitForSelector(".he-record", { timeout: 20000 });
  await page.keyboard.press("Escape");
  await page.keyboard.up("m");
  await frame.waitForSelector(".he-speech", { hidden: true });
  await delay(800);
  const mic = await (await frame.$(".he-talk")).boundingBox();
  await page.mouse.move(mic.x + mic.width / 2, mic.y + mic.height / 2);
  await page.mouse.down();
  await frame.waitForSelector(".he-record");
  await delay(3800);
  await page.mouse.up();
  await frame.waitForSelector(".he-result.undo, .he-result.error", { timeout: 100000 });
  assert.equal(await frame.$eval("#product", (el) => el.value), "srv",
    await frame.$eval(".he-speech", (el) => el.innerText));
  assert.equal(await station(), scan);
  assert(await frame.evaluate(() => window.tracks.length === 2 &&
    window.tracks.every((t) => t.readyState === "ended")));
  assert.equal(await page.$(".he-speech"), null);
  assert.equal(JSON.parse(Buffer.from(new URL(page.url()).hash.slice(7), "base64url"))
    .workspace.panes[0].moment, "Reflectivity");
  await frame.click(".he-actions button");
  await frame.waitForFunction(() => {
    const picker = document.getElementById("product");
    return !picker.disabled && picker.value === "ref";
  }, { timeout: 100000 });
  assert.equal(await station(), scan);
  // Closing the workstation mid-hold must stop capture before detaching
  // its document. Releasing M on the map must not submit the old turn.
  await page.keyboard.down("m");
  await frame.waitForSelector(".he-record");
  await page.evaluate(() => {
    const iframe = document.querySelector("#storm-volume iframe");
    window.volumeTracks = iframe.contentWindow.tracks;
    iframe.liveVolume.close();
  });
  await page.waitForSelector("#storm-volume", { hidden: true });
  await page.keyboard.up("m");
  assert(await page.evaluate(() => window.volumeTracks.length === 3 &&
    window.volumeTracks.every((track) => track.readyState === "ended")));
  assert.equal(await page.$(".he-speech"), null);
  await page.keyboard.down("m");
  await page.waitForSelector(".he-record", { timeout: 20000 });
  await page.keyboard.press("Escape");
  await page.keyboard.up("m");
  await page.waitForSelector(".he-speech", { hidden: true });
  assert(await page.evaluate(() => window.__micTracks.every((track) => track.readyState === "ended")));
  if (dallas) await page.click(".rd-projection button:first-child");
  console.log("Storm volume shared pack, Escape, mic, SRV, Undo, teardown and map isolation passed.");
}

// Use the same queue as the worker. Check the rendered scene, not just the acknowledgement.
async function checkNavigation(page) {
  const scene = async () => page.evaluate(() => {
    if (!location.hash.startsWith("#scene=")) return null;
    return JSON.parse(atob(location.hash.slice(7).replaceAll("-", "+").replaceAll("_", "/"))).workspace;
  });
  async function until(check, name) {
    const deadline = Date.now() + 20000;
    let w;
    do {
      w = await scene();
      if (w && check(w)) return w;
      await delay(110);
    } while (Date.now() < deadline);
    throw Error(name + " failed " + JSON.stringify(w?.panes.map(({ site, lon, lat, zoom, pitch_deg }) => [site,lon,lat,zoom,pitch_deg])));
  }
  let next = 1000;
  async function say(key, expected = "done") {
    const response = await page.evaluate(async (key, id) => {
      const glue = performance.getEntriesByType("resource")
        .find((entry) => /\/dist\/hookecho-[a-f0-9]+\.js/.test(entry.name)).name;
      const { radar_dock } = await import(glue);
      const result = new Promise((resolve, reject) => {
        const timer = setTimeout(() => reject(Error("Voice event timeout")), 12000);
        const onResult = ({ detail }) => {
          if (detail.id === id && detail.state !== "started") {
            clearTimeout(timer);
            window.removeEventListener("hookecho-voice", onResult);
            resolve(detail);
          }
        };
        window.addEventListener("hookecho-voice", onResult);
      });
      if (key === "apply" || key === "cancel") radar_dock("voice:" + key, id);
      else {
        radar_dock("voice:begin", id);
        radar_dock("voice:heard:" + key, id);
      }
      return result;
    }, key, key === "apply" || key === "cancel" ? next : ++next);
    assert.equal(response.state, expected, key + " " + response.label);
    return response.label;
  }
  const start = await until((w) => w.panes[0].site === "KFWS", "station");
  const initial = start.panes[0];
  await say("view:unknown", "error");
  await say("pin:school", "error");
  await say("center:school", "review");
  await say("cancel", "closed");
  await say("place:school", "error");
  await say("center:school", "review");
  await say("apply");
  await say("center:school", "error");
  await say("place:school", "review");
  await say("cancel", "closed");
  await page.waitForFunction(() => JSON.parse(localStorage.getItem("hookecho-settings")).markers?.length);
  const saved = await page.evaluate(() => JSON.parse(localStorage.getItem("hookecho-settings")).markers);
  assert.equal(saved.length, 1);
  assert.equal(saved[0].name, "School");
  assert.ok(!saved[0].home && Math.abs(saved[0].lon - initial.lon) < 0.00001 && Math.abs(saved[0].lat - initial.lat) < 0.00001);
  await say("center:temporary", "review");
  await page.focus("#hookecho");
  await page.keyboard.down("w");
  await delay(310);
  await page.keyboard.up("w");
  const north = await until((w) => w.panes[0].lat > initial.lat, "W");
  await delay(800);
  const rest = (await scene()).panes[0];
  assert.ok(rest.lat >= north.panes[0].lat);
  await say("apply", "error"); // Camera moved since review
  await say("place:temporary", "error");
  await page.focus(".he-talk");
  await page.keyboard.press("d");
  const east = await until((w) => w.panes[0].lon > rest.lon, "D");
  await page.keyboard.press("a");
  await until((w) => w.panes[0].lon < east.panes[0].lon, "A");
  await page.keyboard.press("s");
  await until((w) => w.panes[0].lat < rest.lat, "S");
  const zoom = (level, name) => until((w) => w.panes.every((p) => Math.abs(p.zoom - level) < 0.001), name);
  await say("view:zoomIn");
  await zoom(rest.zoom + 1, "Voice zoom in");
  await say("view:zoomOut");
  await zoom(rest.zoom, "Voice zoom out");
  await page.focus(".he-talk");
  await page.keyboard.press("z");
  await page.keyboard.press("z");
  await zoom(rest.zoom + 2, "Two quick Z presses from the toolbar");
  await page.keyboard.press("x");
  await zoom(rest.zoom + 1, "X");
  await page.keyboard.down("Control");
  await page.keyboard.press("z");
  await page.keyboard.up("Control");
  await delay(750);
  assert.ok(Math.abs((await scene()).panes[0].zoom - rest.zoom - 1) < 0.001, "Ctrl+Z must not move the map");
  await page.evaluate(() => {
    const input = document.createElement("input");
    input.id = "wasd-test";
    document.body.append(input);
    input.focus();
  });
  const beforeTyping = (await scene()).panes[0];
  await page.keyboard.type("wasddzzx");
  await page.keyboard.press("PageUp");
  assert.equal(await page.evaluate(() => document.activeElement.id), "wasd-test");
  assert.equal(await page.$eval("#wasd-test", (i) => i.value), "wasddzzx");
  await page.$eval("#wasd-test", (i) => i.remove());
  await delay(800);
  const afterTyping = (await scene()).panes[0];
  assert.deepEqual([afterTyping.lon, afterTyping.lat], [beforeTyping.lon, beforeTyping.lat]);
  assert.equal(afterTyping.zoom, beforeTyping.zoom);
  // No OS repeats. A single keydown must keep moving until keyup.
  for (const [key, sign] of [["z", 1], ["x", -1], ["PageUp", 1], ["PageDown", -1]]) {
    const startZoom = (await scene()).panes[0].zoom;
    await page.focus(".he-talk");
    await page.keyboard.down(key);
    try {
      await until((w) => sign * (w.panes[0].zoom - startZoom) > 2, "Held " + key);
    } finally {
      await page.keyboard.up(key);
    }
    await delay(950);
    const endZoom = (await scene()).panes[0].zoom;
    await delay(950);
    assert.equal((await scene()).panes[0].zoom, endZoom, "Zoom must stop on release of " + key);
  }
  await say("view:dual");
  await until((w) => w.panes.length === 2 && w.link_cameras, "Dual");
  await say("view:3d");
  const dual = await until((w) => w.panes.every((p) => p.pitch_deg > 0), "3D");
  await page.focus("#hookecho");
  await page.keyboard.press("x");
  await zoom(dual.panes[0].zoom - 1, "linked 3D zoom");
  await page.keyboard.press("d");
  await until((w) => w.panes.every((p) => p.lon > dual.panes[0].lon), "linked 3D pan");
  await say("view:2d");
  await until((w) => w.panes.every((p) => p.pitch_deg === 0), "2D");
  await say("view:quad");
  await until((w) => w.panes.length === 4 && w.link_cameras, "Quad");
  await say("view:radar");
  await until((w) => w.panes.length === 1 && w.panes[0].site === "KFWS", "Radar");
  await say("view:national");
  const national = await until((w) => !w.panes[0].site && !w.panes[0].show_radar, "National");
  await say("view:zoomIn");
  await zoom(national.panes[0].zoom + 1, "National voice zoom");
  await page.waitForSelector(".he-talk", { visible: true });
  await say("product:VEL", "error");
  await say("view:radar");
  await until((w) => w.panes[0].site === "KFWS", "return to station");
  await say("view:zoomMax");
  await zoom(20, "Voice zoom in all the way");
  // The shared scene updates at most every 750 ms and can capture a zoom in
  // progress. Compare settled render frames, then verify the scene caught up.
  await page.evaluate(() => { globalThis.__hookechoMapTraceEnabled = true; });
  const settledZoom = async () => {
    const frame = await page.evaluate(() => globalThis.__hookechoMapTrace?.frames.length ?? 0);
    const result = await page.waitForFunction((previous) => {
      const frames = globalThis.__hookechoMapTrace?.frames;
      if (!frames || frames.length < previous + 2) return false;
      const last = frames.at(-1);
      return !last[10] && last[3] < 5 && { zoom: last[3] };
    }, { timeout: 20000 }, frame);
    return (await result.jsonValue()).zoom;
  };
  await say("view:zoomMin");
  const widest = await settledZoom();
  await zoom(widest, "Voice zoom out all the way");
  await say("view:zoomOut");
  assert.ok(Math.abs(await settledZoom() - widest) < 0.001, "Reached map minimum");
  await page.evaluate(() => { globalThis.__hookechoMapTraceEnabled = false; });
  await say("center:");
  await delay(450);
  await say("view:quad", "error");
}
