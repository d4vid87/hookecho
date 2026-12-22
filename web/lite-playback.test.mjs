import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";

const script = readFileSync(new URL("./lite/app.js", import.meta.url), "utf8");
const appWithoutBoot = script.slice(0, script.lastIndexOf("\nmain().catch("));

test("Lite paints cased warning perimeters in order and only fills the tornado", async () => {
  const output = [];
  const paint = {
    clearRect() {}, beginPath() {}, moveTo() {}, lineTo() {}, closePath() {},
    fill(rule) { output.push([this.fillStyle, rule]); },
    stroke() { output.push([this.strokeStyle, this.lineWidth]); },
  };
  const canvas = { width: 1000, height: 700, getContext: () => paint };
  const document = {
    getElementById: (id) => id === "warns" ? { replaceChildren() {} } : canvas,
    createElement: () => ({ style: {} }),
    createTextNode: (text) => text,
  };
  const documentFeatures = [
    ["Tornado Warning", ""], ["Severe Thunderstorm Warning", ""],
    ["Tornado Warning", "Tornado Emergency"], ["Flash Flood Warning", ""],
  ].map(([event, headline]) => ({
    properties: { event, headline },
    geometry: { type: "Polygon", coordinates: [[[-97, 33], [-97, 32.9], [-97.1, 32.9], [-97, 33]]] },
  }));
  const context = vm.createContext({
    document, URLSearchParams, AbortController, setTimeout, clearTimeout, location: { search: "" },
    fetch: async () => ({ ok: true, json: async () => ({ features: documentFeatures }) }),
  });
  vm.runInContext(appWithoutBoot, context);
  await vm.runInContext("state.site = { lon: -97, lat: 33 }; loadWarnings()", context);
  assert.deepEqual(output, [
    ["#070e15", 7], ["#49ae42", 5],
    ["#070e15", 7], ["#efc332", 5],
    ["#e000020f", "evenodd"], ["#070e15", 11], ["#e00002", 9],
    ["#070e15", 12], ["#ff2fe1", 10], ["#070e15", 2],
  ]);
  output.length = 0;
  canvas.width = 300;
  vm.runInContext("drawWarnings()", context);
  assert.ok(Math.abs(output.find(([color]) => color === "#e00002")[1] - 5.4) < 0.001);
  vm.runInContext("warningFeed[0].expires = Date.now() - 1", context);
  context.fetch = async () => ({ ok: false });
  await vm.runInContext("loadWarnings()", context);
  assert.equal(vm.runInContext("state.warnings.length", context), 3);
  assert(vm.runInContext("warningFailed", context));
});

test("Lite skips stale map records and retries the primary after a failed request", async () => {
  const now = Date.now();
  const record = (age) => ({
    properties: {
      prod_type: "Tornado Warning", cap_id: "fixture", idp_filedate: now - age,
      issuance: new Date(now - 60000).toISOString(), expiration: new Date(now + 60000).toISOString(),
    },
    geometry: {type: "Polygon", coordinates: [[[-97, 33], [-97, 32.9], [-97.1, 32.9], [-97, 33]]]},
  });
  const calls = [];
  const context = vm.createContext({
    URLSearchParams, AbortController, setTimeout, clearTimeout, location: {search: ""},
    fetch: async (url, {signal}) => {
      calls.push(url);
      assert(signal instanceof AbortSignal);
      if (calls.length === 1) return {ok: false};
      const features = calls.length === 2 ? [record(1000), record(3600000)] : [];
      return {ok: true, json: async () => ({features})};
    },
  });
  const run = code => vm.runInContext(code, context);
  run(appWithoutBoot);
  await run("drawWarnings = () => {}; loadWarnings()");
  assert.equal(run("warningFeed.length"), 1);
  assert.equal(run("warningBackup"), true);
  assert.match(calls[1], /MapServer\/0\/query/);
  await run("loadWarnings()");
  assert.equal(run("warningFeed.length"), 0);
  assert.equal(run("warningBackup"), false);
  assert.equal(calls.length, 3);
  assert.equal(calls[0], calls[2]);
});

test("Lite paints at the scan cadence, holds the newest scan, and retains decoded frames on refresh", async () => {
  const timers = new Map();
  const drawn = [];
  const decoded = [];
  let now = 0;
  let sequence = 0;
  let downloads = 0;
  let keys = [];

  const viewer = {
    add_frame(bytes) { decoded.push(bytes[0]); return true; },
    trim_frames(count) { decoded.splice(0, decoded.length - count); },
    clear_frames() { decoded.length = 0; },
    render(_canvas, index) { drawn.push(decoded[index]); },
  };
  const label = {};
  const document = { hidden: false, getElementById: () => label };
  const context = vm.createContext({
    document, URLSearchParams, location: { search: "" },
    mockViewer: viewer, mockCanvas: { clearRect() {}, canvas: {} },
    listedKeys: () => keys, performance: { now: () => now },
    setTimeout(callback, ms) {
      if (ms === 0) {
        queueMicrotask(callback); // the decoder yielding between scans
        return 0;
      }
      timers.set(++sequence, { due: now + ms, callback });
      return sequence;
    },
    clearTimeout: (id) => timers.delete(id),
    async fetch(url) {
      downloads++;
      return { ok: true, arrayBuffer: async () => Uint8Array.of(Number(url.slice(-2))).buffer };
    },
  });
  const evaluate = (code) => vm.runInContext(code, context);
  // Use the actual loader and renderer scheduler. Replace only DOM boot, the catalog and WASM.
  evaluate(appWithoutBoot);
  evaluate("viewer = mockViewer; ctx = mockCanvas; listKeys = listedKeys");
  const scan = (second) => "FWS_N0B_2026_12_04_10_00_" + String(second).padStart(2, "0");
  function nextTimer() {
    assert.equal(timers.size, 1, "a visible playing loop has exactly one playback timer");
    return [...timers.entries()][0];
  }
  function wake(at) {
    const [id, { due, callback }] = nextTimer();
    assert.ok(at >= due);
    timers.delete(id);
    now = at;
    callback();
  }

  keys = [1, 2, 3].map(scan);
  await evaluate("loadLoop()");
  assert.equal(drawn.at(-1), 3);
  keys = [scan(0)];
  await evaluate("loadLoop()");
  assert.deepEqual(decoded, [1, 2, 3]);
  assert.equal(nextTimer()[1].due, 2000);
  wake(2010);
  assert.equal(drawn.at(-1), 1);
  assert.equal(nextTimer()[1].due, 2125, "a late refresh does not cause cumulative drift");
  wake(2132);
  assert.equal(drawn.at(-1), 2);
  evaluate("viewer.render(ctx, state.frame)");
  assert.equal(drawn.at(-1), 2, "resizing redraws the visible scan");

  keys = [2, 3, 4].map(scan);
  await evaluate("loadLoop()");
  assert.equal(downloads, 4, "only the new scan is fetched");
  assert.deepEqual(decoded, [2, 3, 4], "overlapping decoded frames are reused");
  assert.equal(drawn.at(-1), 2);
  wake(2450);
  assert.equal(drawn.at(-1), 3);
  assert.equal(nextTimer()[1].due, 2575, "a long stall does not cause a burst of scans");

  evaluate("state.playing = false; schedulePlayback()");
  assert.equal(timers.size, 0);
  document.hidden = true;
  evaluate("state.playing = true; schedulePlayback()");
  assert.equal(timers.size, 0);
  document.hidden = false;
  evaluate("schedulePlayback()");
  assert.equal(nextTimer()[1].due, 2575);

  keys = [8, 9].map(scan);
  await evaluate("loadLoop(true)");
  assert.deepEqual(decoded, [8, 9]);
  assert.equal(drawn.at(-1), 9, "the new source opens on its newest scan");
  assert.match(label.textContent, /2\/2$/);
});

test("a fridge downloads only the three newest scans and ordinary Lite keeps its six", async () => {
  const keys = Array.from({ length: 8 }, (_, n) => "FWS_N0B_2026_12_04_10_00_0" + n);
  for (const fridge of [true, false]) {
    const context = vm.createContext({
      URLSearchParams, location: { search: "" }, hookechoFamilyHub: fridge,
      fetch: async () => ({ ok: true, text: async () => keys.map(k => `<Key>${k}</Key>`).join("") }),
    });
    vm.runInContext(appWithoutBoot, context);
    const listed = await vm.runInContext('state.site = { id: "KFWS" }; listKeys()', context);
    assert.deepEqual([...listed], keys.slice(fridge ? -3 : -6));
  }
});

test("warning visibility handles enclosure, holes, and crossing edges", () => {
  const ctx = vm.createContext({ URLSearchParams, location: { search: "" } });
  vm.runInContext(appWithoutBoot, ctx);
  const box = { west: -1, east: 1, south: -1, north: 1 };
  const ring = (x, y) => [[-x,-y],[x,-y],[x,y],[-x,y],[-x,-y]];
  assert(ctx.visiblePolygon([ring(3, 3)], box));
  assert(ctx.visiblePolygon([ring(3, 0.2)], box));
  assert(!ctx.visiblePolygon([ring(3, 3), ring(2, 2)], box));
});
