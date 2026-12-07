import assert from "node:assert/strict";
import test from "node:test";
import worker, { GO_TARGETS, trackedRedirect } from "../public/_worker.js";
import { applySmartCtas } from "../src/scripts/smart-cta.js";

const placements = {
  web: "hero",
  download: "final",
  android: "nav",
  "hookecho-source": "footer",
  "hookecho-youtube": "footer",
  stormdesk: "homepage",
  "stormdesk-release": "stormdesk-hero",
  "stormdesk-source": "stormdesk-final",
  "stormdesk-youtube": "footer",
};

test("allowlisted CTA redirects keep working and record only aggregate fields", () => {
  for (const [target, destination] of Object.entries(GO_TARGETS)) {
    const points = [];
    const placement = placements[target];
    const response = trackedRedirect(
      new Request(`https://hookecho.io/go/${target}/${placement}`),
      { CTA_ANALYTICS: { writeDataPoint: (point) => points.push(point) } },
    );

    assert.equal(response.status, 302);
    assert.equal(response.headers.get("location"), new URL(destination, "https://hookecho.io").href);
    assert.deepEqual(points, [{ blobs: [target, placement], doubles: [1] }]);
  }
});

test("promotion channel placements are allowlisted without opening arbitrary targets", () => {
  for (const placement of ["bluesky", "mastodon", "discord", "facebook", "instagram", "youtube", "footer"]) {
    assert.equal(
      trackedRedirect(new Request(`https://hookecho.io/go/hookecho-source/${placement}`), {}).status,
      302,
    );
  }
  assert.equal(
    trackedRedirect(new Request("https://hookecho.io/go/hookecho-source/reddit"), {}).status,
    404,
  );
});

test("invalid routes are blocked and analytics is optional", async () => {
  assert.equal(
    trackedRedirect(new Request("https://hookecho.io/go/web/unknown"), {}).status,
    404,
  );
  assert.equal(
    trackedRedirect(new Request("https://hookecho.io/go/unknown/hero"), {}).status,
    404,
  );
  assert.equal(
    trackedRedirect(new Request("https://hookecho.io/go/web/hero"), {}).status,
    302,
  );

  const points = [];
  const head = await worker.fetch(new Request("https://hookecho.io/go/web/hero", { method: "HEAD" }), {
    CTA_ANALYTICS: { writeDataPoint: (point) => points.push(point) },
  });
  assert.equal(head.status, 302);
  assert.deepEqual(points, []);
});

test("the retired product route redirects to StormDesk", async () => {
  const response = await worker.fetch(
    new Request(`https://hookecho.io/${"weather" + "desk"}/`),
    { ASSETS: { fetch: () => new Response("asset") } },
  );
  assert.equal(response.status, 301);
  assert.equal(response.headers.get("location"), "https://hookecho.io/stormdesk/");
});

test("the retired live radar page follows the move to Hammond", async () => {
  const response = await worker.fetch(new Request("https://hookecho.io/radar/klix/"), {});
  assert.equal(response.status, 301);
  assert.equal(response.headers.get("location"), "https://hookecho.io/radar/khdc/");
});

test("city and ZIP searches return address choices while rejecting empty searches", async () => {
  const originalFetch = globalThis.fetch;
  try {
    let target;
    globalThis.fetch = async (url) => {
      target = url;
      return Response.json([{ lat: "33.0983846", lon: "-96.1001322", display_name: "Greenville, Hunt County, Texas", address: { town: "Greenville", state: "Texas", postcode: "75402" } }, { lat: "33.12", lon: "-96.11", display_name: "Another Greenville address", address: { road: "Main St", house_number: "10", town: "Greenville", state: "Texas" } }]);
    };
    const result = await worker.fetch(new Request("https://hookecho.io/api/place?q=75402"), {});
    assert.equal(result.status, 200);
    assert.equal(target.searchParams.get("q"), "75402");
    assert.equal(target.searchParams.get("limit"), "5");
    assert.deepEqual(await result.json(), [{ label: "Greenville, Texas, 75402", address: "Greenville, Hunt County, Texas", lat: 33.0983846, lon: -96.1001322 }, { label: "10 Main St, Greenville, Texas", address: "Another Greenville address", lat: 33.12, lon: -96.11 }]);
    assert.equal((await worker.fetch(new Request("https://hookecho.io/api/place?q="), {})).status, 400);
  } finally { globalThis.fetch = originalFetch; }
});

test("Android visitors keep live radar primary and see the install note", () => {
  const node = (placement) => ({
    attrs: new Map([["data-placement", placement], ["hidden", ""]]),
    textContent: "unchanged",
    getAttribute(name) { return this.attrs.get(name); },
    setAttribute(name, value) { this.attrs.set(name, value); },
    removeAttribute(name) { this.attrs.delete(name); },
  });
  const primary = node("hero");
  const secondary = node("hero");
  const note = node("hero");
  const root = {
    querySelectorAll(selector) {
      return selector === "[data-smart-primary]"
        ? [primary]
        : selector === "[data-smart-secondary]" ? [secondary] : [note];
    },
  };

  applySmartCtas("Mozilla/5.0 (Linux; Android 16)", root);
  assert.equal(primary.textContent, "unchanged");
  assert.equal(secondary.textContent, "unchanged");
  assert.equal(note.attrs.has("hidden"), false);

  const unchanged = node("final");
  applySmartCtas("Mozilla/5.0 (iPhone)", {
    querySelectorAll: () => [unchanged],
  });
  assert.equal(unchanged.textContent, "unchanged");
});

test("DFW action routes count only allowed sources and use fixed app destinations", async () => {
  const points = [];
  const env = {CTA_ANALYTICS: {writeDataPoint: point => points.push(point)}};
  const ask = (path, init) => worker.fetch(new Request(`https://hookecho.io${path}`, init), env);
  const replay = "/go/dfw-replay/x?scan=2026-11-30T22:42:18.000Z&lon=-96.9&lat=32.8";
  assert.equal((await ask(replay)).headers.get("location"),
    "https://app.hookecho.io/#goto=KFWS,-96.9,32.8,8,2026-11-30T22:42:18.000Z,REF");
  assert.equal((await ask(replay, {method: "HEAD"})).status, 302);
  assert.equal((await ask(replay + "&lon=-97")).status, 400);
  assert.equal((await ask(replay.replace("32.8", "0"))).status, 400);
  assert.equal((await ask(replay.replace("22:42:18.000Z", "25:42:18.000Z"))).status, 400);
  assert.equal((await ask(replay.replace("/x?", "/header?"))).status, 404);
  assert.equal((await ask("/go/dfw-observation/signage")).headers.get("location"),
    "https://app.mystormdesk.com/lite/?lat=32.8998&lon=-97.0403&name=Dallas%E2%80%93Fort%20Worth");
  assert.equal((await ask("/go/dfw-observation/x", {headers: {"user-agent": "Twitterbot"}})).status, 302);
  assert.equal((await ask("/go/dfw-sharing/obs")).status, 405);
  assert.equal((await ask("/go/dfw-sharing/obs", {method: "POST", headers: {origin: "https://other.example"}})).status, 403);
  assert.equal((await ask("/go/dfw-sharing/classroom", {method: "POST", headers: {origin: "https://hookecho.io"}})).status, 204);
  assert.deepEqual(points.map(point => point.blobs), [
    ["dfw-replay", "x"], ["dfw-observation", "signage"], ["dfw-sharing", "classroom"],
  ]);
});
