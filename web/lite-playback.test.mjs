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
    fetch: async () => ({ ok: true, json: async () => ({ updated: new Date().toISOString(), features: documentFeatures }) }),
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
      return {ok: true, json: async () => ({updated: new Date(now).toISOString(), features})};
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
    document, AbortController, URLSearchParams, location: { search: "" },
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
      Date: class extends Date { static now() { return Date.UTC(2026, 11, 4, 12); } },
      AbortController, setTimeout, clearTimeout, URLSearchParams, location: { search: "" }, hookechoFamilyHub: fridge,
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

function offline(fetch, source = appWithoutBoot) {
  const timers = new Set();
  const now = Date.UTC(2026, 0, 1, 0, 1);
  const context = vm.createContext({
    fetch, AbortController, URLSearchParams, location: { search: "" },
    Date: class extends Date { static now() { return now; } },
    setTimeout(fn, delay) {
      if (delay === 0) return queueMicrotask(fn);
      timers.add(fn);
      return fn;
    },
    clearTimeout(fn) { timers.delete(fn); },
  });
  const run = code => vm.runInContext(code, context);
  run(source);
  return { run, timers, context };
}

test("Lite validates unique UTC keys across midnight", async () => {
  for (const [id, site] of Object.entries({ KFWS: "FWS", PAHG: "AHG", PHKI: "HKI", TJUA: "JUA", PGUA: "GUA", TLX: "TLX" })) {
    const prefix = site + "_N0B_";
    const today = prefix + "2026_01_01_00_00_59";
    const yesterday = prefix + "2025_12_31_23_59_59";
    const { run } = offline(async url => {
      const keys = url.includes("2026_01_01") ? [
        today, today, today.replace("59", "60"), today.replace("00_00", "00_02"),
        today.replace("N0B", "N0G"), "XXX" + today.slice(3),
      ] : [yesterday, yesterday.replace("23", "24")];
      return { ok: true, text: async () => keys.map(k => `<Key>${k}</Key>`).join("") };
    });
    assert.deepEqual([...await run(`state.site = {id:"${id}"}; listKeys()`)], [yesterday, today]);
    assert.equal(run('keyTime("TLX_N0B_2025_02_29_00_00_00")'), null);
  }
});

test("Lite aborts stalled requests and bodies and recovers", async () => {
  const stall = () => new Promise(() => {});
  for (const body of ["text", "arrayBuffer", "json"]) {
    for (const pending of [true, false]) {
      let signal;
      const { run, timers, context } = offline((url, options) => {
        signal = options.signal;
        return pending ? stall() : Promise.resolve({ ok: true, [body]: stall });
      });
      const request = run(`readFeed("/fixture", "${body}")`);
      await Promise.resolve();
      for (const fire of timers) fire();
      assert.equal(await request, null);
      assert(signal.aborted);
      context.fetch = async () => ({ ok: true, [body]: async () => "ready" });
      assert.equal(await run(`readFeed("/fixture", "${body}")`), "ready");
      assert.equal(timers.size, 0);
    }
  }
});

test("Lite reconciles cancellations across pages and marks partial results", async () => {
  const next = "https://api.weather.gov/alerts/active?cursor=2";
  const alert = (id, fields = {}) => ({
    properties: { id, event: "Tornado Warning", ...fields },
    geometry: { type: "Polygon", coordinates: [[[0,0],[1,0],[0,1],[0,0]]] },
  });
  const updated = "2026-01-01T00:00:00Z";
  const first = { updated, pagination: { next }, features: [
    alert("cancelled"), alert("active"), alert("future", { effective: "2026-01-02T00:00:00Z" }),
    alert("expired", { expires: "2025-12-31T00:00:00Z" }),
  ] };
  const second = { updated, features: [{ properties: { messageType: "Cancel", references: [{ identifier: "cancelled" }] } }] };
  const { run, context } = offline(async url => ({ ok: true, json: async () => url.endsWith("cursor=2") ? second : first }));
  const complete = await run("fetchWarnings(false)");
  assert.equal(complete.length, 1);
  assert.equal(complete.incomplete, false);
  context.fetch = async url => ({ ok: !url.endsWith("cursor=2"), json: async () => first });
  const partial = await run("fetchWarnings(false)");
  assert.equal(partial.length, 2);
  assert(partial.incomplete);
});

test("Lite does not report an undated or stale primary feed as clear", async () => {
  for (const updated of [undefined, "bad", "2025-12-31T23:00:00Z", "2026-01-02T00:00:00Z"]) {
    const { run } = offline(async () => ({ ok: true, json: async () => ({ updated, features: [] }) }));
    assert.equal(await run("fetchWarnings(false)"), null);
  }
});

test("Lite reports incomplete coverage for invalid effective times and unmappable replacements", async () => {
  const geometry = {type:"Polygon", coordinates:[[[0,0],[1,0],[0,1],[0,0]]]};
  const original = {properties:{id:"original", event:"Tornado Warning"}, geometry};
  const updated = "2026-01-01T00:00:00Z";
  const change = {messageType:"Update", references:[{identifier:"original"}], event:"Tornado Warning"};
  for (const bad of [null, {type:"Point", coordinates:[0,0]}, {type:"Polygon", coordinates:[[]]},
    {type:"Polygon", coordinates:[[[0,0],[0,0],[0,0],[0,0]]]},
    {type:"Polygon", coordinates:[[[0,0],[1,1],[2,2],[0,0]]]},
    {type:"MultiPolygon",coordinates:[[[[0,0],[1,0],[0,null],[0,0]]]]}]) {
    const features = [original, {properties:change, geometry:bad}];
    const {run, context} = offline(async () => ({ok:true, json:async () => ({updated,features})}));
    const status = {replaceChildren(...nodes) { this.textContent = nodes.join(""); }};
    const canvas = {width:100, height:100, getContext:() => ({clearRect(){}})};
    context.document = {getElementById:id => id === "warns" ? status : canvas, createTextNode:text=>text};
    await run("state.site = {lon:0, lat:0}; loadWarnings()");
    assert.equal(run("state.warnings.length"), 0);
    assert.match(status.textContent, /Warnings incomplete/);
  }
  for (const messageType of ["Cancel", "Update", "Alert"]) {
    const features = [original, {properties:{...change,messageType,effective:"invalid"}, geometry}];
    const {run} = offline(async () => ({ok:true, json:async () => ({updated,features})}));
    const feed = await run("fetchWarnings(false)");
    assert.equal(feed.length, 1);
    assert.equal(feed.incomplete, true);
  }
});

test("Lite aborts a stalled error body and recovers on the next request", async () => {
  let signal;
  const { run, context, timers } = offline(async (_, options) => {
    signal = options.signal;
    return { ok: false, json: () => new Promise(() => {}) };
  });
  assert.equal(await run('readFeed("/bad", "json")'), null);
  assert(signal.aborted);
  assert.equal(timers.size, 0);
  context.fetch = async () => ({ ok: true, json: async () => 42 });
  assert.equal(await run('readFeed("/ok", "json")'), 42);
});

test("Lite applies cancellations and expirations effective during pagination", async () => {
  let now = Date.parse("2026-01-01T00:01:00Z");
  const updated = new Date(now).toISOString();
  const boundary = new Date(now + 500).toISOString();
  const geometry = { type: "Polygon", coordinates: [[[0,0],[1,0],[0,1],[0,0]]] };
  const { run, context } = offline(async url => {
    if (url.endsWith("cursor=2")) {
      now += 1000;
      return { ok: true, json: async () => ({ updated, features: [
        { properties: { messageType: "Cancel", effective: boundary, references: [{ identifier: "A" }] } },
      ] }) };
    }
    return { ok: true, json: async () => ({ updated,
      pagination: { next: "https://api.weather.gov/alerts/active?cursor=2" },
      features: [
        { geometry, properties: { id: "A", event: "Tornado Warning" } },
        { geometry, properties: { id: "B", event: "Tornado Warning", expires: boundary } },
      ],
    }) };
  });
  context.Date = class extends Date { static now() { return now; } };
  const result = await run("fetchWarnings(false)");
  assert.equal(result.length, 0);
  assert.equal(result.incomplete, false);
});

test("Lite rejects malformed CAP times before replacing an active warning", async () => {
  const geometry = { type: "Polygon", coordinates: [[[0,0],[1,0],[0,1],[0,0]]] };
  const original = { properties: { id: "A", event: "Tornado Warning" }, geometry };
  const updated = "2026-01-01T00:00:00+00:00";
  for (const messageType of ["Cancel", "Update"]) {
    for (const field of ["effective", "expires", "ends"]) {
      for (const invalid of [0, "0", "2025-02-30T10:30:00Z", "2025-01-01", "2025-01-01T24:00:00Z",
        "2025-01-01T16:30:00", "2025-02-29T12:00:00-06:00", "2025-06-31T05:30:00.001+02:00"]) {
        const change = { properties: { messageType, [field]: invalid, references: [{identifier:"A"}],
          event: "Severe Thunderstorm Warning" }, geometry };
        const { run } = offline(async () => ({ ok:true, json:async () => ({updated, features:[original, change]}) }));
        const feed = await run("fetchWarnings(false)");
        assert.equal(feed.length, 1, field + " " + invalid);
        assert.equal(feed[0].event, "Tornado Warning");
        assert.equal(feed.incomplete, true);
      }
    }
  }
  const { run } = offline();
  assert.equal(run('capTime("2024-02-29T23:59:59.123-06:00")'), Date.parse("2024-03-01T05:59:59.123Z"));
});

test("Lite ignores a late empty response after a newer active warning", async () => {
  const delayed = Promise.withResolvers();
  const updated = "2026-01-01T00:00:00Z";
  const geometry = { type: "Polygon", coordinates: [[[0,0],[1,0],[0,1],[0,0]]] };
  const properties = { event: "Tornado Warning", ends: null, expires: "2026-01-01T00:30:00Z" };
  let calls = 0;
  const { run, timers } = offline(async () => ++calls === 1 ? delayed.promise :
    { ok: true, json: async () => ({ updated, features: [{ geometry, properties }] }) });
  const older = run("drawWarnings = () => {}; loadWarnings()");
  await run("loadWarnings()");
  delayed.resolve({ ok: true, json: async () => ({ updated, features: [] }) });
  await older;
  assert.equal(run("warningFeed[0].event"), properties.event);
  assert.equal(run("warningFeed[0].expires"), Date.parse(properties.expires));
  assert.equal(run("warningFeed.incomplete"), false);
  assert.equal(timers.size, 0);
});

const settle = () => new Promise(resolve => setImmediate(resolve));

test("Lite startup falls back after stalled geolocation and enables controls while feeds stall", async () => {
  for (const body of [false, true]) {
    const sites = [{id:"KFWS"}, {id:"KTLX"}];
    const signals = [];
    const stalled = () => new Promise(() => {});
    const {run, context, timers} = offline(async (url, {signal}) => {
      if (url === "./sites.json") return {ok:true, json:async () => sites};
      signals.push(signal);
      return body ? {ok:true, json:stalled, text:stalled} : stalled();
    }, appWithoutBoot.replace("await import(globalThis.__liteGlue)", "mockGlue"));
    const actions = new Map();
    const elements = new Map();
    Object.assign(context, {
      mockGlue: {default() {}, Viewer: class { set_product() {} }},
      matchMedia: () => ({matches:false}), addEventListener() {}, setInterval() {},
      performance: {now:()=>0},
      document: {
        body: {classList:{toggle() {}}}, addEventListener() {},
        getElementById(id) {
          if (!elements.has(id)) elements.set(id, {
            setAttribute() {}, addEventListener(event, fn) { actions.set(id + "/" + event, fn); },
          });
          return elements.get(id);
        },
      },
    });
    const boot = run("fillPicker = applyView = permalink = drawWarnings = () => {}; main()");
    await settle();
    assert.equal(timers.size, 1);
    for (const fire of timers) fire();
    await boot;
    assert(signals[0].aborted);
    assert.equal(elements.get("site").value, "KTLX");
    assert(run("state.loading"));
    actions.get("in/click")();
    assert.equal(run("state.zoom"), 10);
    actions.get("play/click")();
    assert.equal(run("state.playing"), false);
    // Today's listing and the primary alerts, then yesterday and the backup.
    for (let i = 0; i < 2; i++) {
      assert.equal(timers.size, 2);
      for (const fire of timers) fire();
      await settle();
    }
    assert.equal(timers.size, 0);
    assert(signals.every(signal => signal.aborted));
    assert.equal(run("state.loading"), false);
    assert.equal(elements.get("time").textContent, "No scans available");
  }
});

test("Lite keeps the last good frame on timeout and discards downloads from a replaced site", async () => {
  for (const body of [false, true]) {
    let next = "01";
    const pending = Promise.withResolvers();
    const decoded = [];
    let stalledSignal;
    const {run, context, timers} = offline(async (url, {signal}) => {
      if (url.includes("list-type")) {
        const prefix = new URL(url, "https://app.test").searchParams.get("prefix");
        return {ok:true, text:async () => prefix.endsWith("2026_01_01") ?
          "<Key>" + prefix + "_00_00_" + next + "</Key>" : ""};
      }
      if (url.endsWith("_02") || url.endsWith("_04")) {
        stalledSignal = signal;
        return body ? {ok:true, arrayBuffer:() => pending.promise} : pending.promise;
      }
      return {ok:true, arrayBuffer:async () => Uint8Array.of(Number(url.slice(-2))).buffer};
    });
    Object.assign(context, {
      document:{getElementById:()=>({})}, performance:{now:()=>0},
      mockViewer:{
        add_frame(bytes) { decoded.push(bytes[0]); return true; },
        clear_frames() { decoded.length = 0; },
        trim_frames(count) { decoded.splice(0, decoded.length - count); },
      },
    });
    await run('viewer = mockViewer; state.site = {id:"KFWS"}; loadLoop()');
    next = "02";
    const stalled = run("loadLoop()");
    await settle();
    assert.equal(timers.size, 1);
    for (const fire of timers) fire();
    await stalled;
    assert(stalledSignal.aborted);
    assert.equal(run("state.loading"), false);
    assert.deepEqual(decoded, [1]);
    assert.equal(run("state.keys[0]"), "FWS_N0B_2026_01_01_00_00_01");
    next = "03";
    await run("loadLoop()");
    assert.deepEqual(decoded, [3]);
    next = "04";
    const old = run("loadLoop()");
    await settle();
    assert(run("state.loading"));
    next = "05";
    await run('state.site = {id:"TJUA"}; loadLoop(true)');
    const late = Uint8Array.of(4).buffer;
    pending.resolve(body ? late : {ok:true, arrayBuffer:async () => late});
    await old;
    assert.deepEqual(decoded, [5]);
    assert.deepEqual([...run("held.keys()")], ["JUA_N0B_2026_01_01_00_00_05"]);
    assert.equal(run("state.loading"), false);
    assert.equal(timers.size, 0);
  }
});
