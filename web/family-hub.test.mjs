import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import vm from "node:vm";

const source = await readFile(new URL("./family-hub.js", import.meta.url), "utf8");
const settle = () => new Promise(resolve => setImmediate(resolve));

function screen({ ua = "SAMSUNG Family Hub 9.0", search = "", embedded = false, supported = true, deny = 0 } = {}) {
  const timers = new Map(), locks = [], notices = [];
  const document = Object.assign(new EventTarget(), {
    visibilityState: "visible",
    documentElement: {dataset: {}},
    createElement: () => ({setAttribute() {}, style: {}, remove() { this.removed = true; }}),
    body: {appendChild(node) { notices.push(node); }},
  });
  const window = new EventTarget();
  window.top = embedded ? {} : window;
  let attempts = 0;
  const wakeLock = {async request(type) {
    assert.equal(type, "screen");
    if (++attempts <= deny) throw new Error("temporarily unavailable");
    const lock = new EventTarget();
    lock.release = async () => {
      lock.released = true;
      lock.dispatchEvent(new Event("release"));
    };
    locks.push(lock);
    return lock;
  }};
  vm.runInNewContext(source, {
    window, document, location: {search}, URLSearchParams, performance,
    navigator: {userAgent: ua, wakeLock: supported ? wakeLock : undefined},
    setTimeout(fn, ms) { timers.set(fn, ms); return fn; },
    clearTimeout(fn) { timers.delete(fn); },
  });
  return {
    window, locks, notices, state: document.documentElement.dataset,
    attempts: () => attempts,
    visible(value) {
      document.visibilityState = value ? "visible" : "hidden";
      document.dispatchEvent(new Event("visibilitychange"));
    },
    fire(event) { window.dispatchEvent(new Event(event)); },
    retry() {
      const scheduled = [...timers].find(([, ms]) => ms === 1000);
      assert(scheduled, "expected an unattended retry");
      timers.delete(scheduled[0]);
      scheduled[0]();
    },
  };
}

test("only the top-level fridge or explicit hub bookmark owns the screen lock", async () => {
  for (const ua of ["FamilyHub", "Family-Hub", "RF27CG5900SRAA", "RF90F29EECRAA"]) {
    assert.equal(screen({ua}).attempts(), 1);
  }
  assert.equal(screen({embedded: true}).attempts(), 0);
  const ua = "Mozilla/5.0 (Android; SAMSUNG) SamsungBrowser/28";
  assert.equal(screen({ua}).attempts(), 0);
  assert.equal(screen({ua: "Tizen SmartTV"}).attempts(), 0);
  assert.equal(screen({ua, search: "?hub=1"}).attempts(), 1);
  const older = screen({ua, search: "?hub=rf27"});
  assert.equal(older.attempts(), 1);
  assert.equal(older.window.hookechoRF27, true);
  assert.equal(screen({ua: "SAMSUNG RF27CG5900SR"}).window.hookechoRF27, true);
  assert.equal(screen({ua: "RF90F29EECRAA"}).window.hookechoRF27, false);
  assert.equal(screen({ua, search: "?hub=1"}).window.hookechoRF27, false);
});

test("visible lock loss recovers unattended and suspend/resume never stacks locks", async () => {
  const s = screen();
  await settle();
  await s.locks[0].release();
  s.retry();
  await settle();
  assert.equal(s.attempts(), 2);
  s.visible(false);
  s.fire("focus");
  assert(s.locks[1].released);
  assert.equal(s.attempts(), 2);
  s.visible(true);
  s.fire("focus");
  s.fire("pointerdown");
  await settle();
  assert.equal(s.attempts(), 3);
  s.fire("pagehide");
  s.fire("pageshow");
  await settle();
  assert.equal(s.attempts(), 4);
  assert.equal(s.state.screenWake, "held");
});

test("a pending request that resolves while hidden is released", async () => {
  const s = screen();
  s.visible(false);
  await settle();
  assert.equal(s.locks[0].released, true);
  s.visible(true);
  await settle();
  assert.equal(s.state.screenWake, "held");
});

test("a denial explains the remedy and the next gesture retries", async () => {
  const s = screen({deny: 1});
  await settle();
  assert.equal(s.state.screenWake, "denied");
  assert.equal(s.notices.length, 1);
  s.fire("pointerdown");
  await settle();
  assert.equal(s.state.screenWake, "held");
  assert(s.notices[0].removed);
  const missing = screen({supported: false});
  assert.equal(missing.state.screenWake, "unsupported");
  assert.match(missing.notices[0].textContent, /display timeout/);
});
