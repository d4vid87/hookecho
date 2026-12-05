import test from "node:test";
import assert from "node:assert/strict";
import worker from "./index.js";

test("missing bundle assets cannot become cached HTML, while valid JS passes through", async () => {
  for (const path of ["/dist/app.js", "/vendor/hls-1.7.3.min.js", "/video-player.js"]) {
    for (const [status, type, expected] of [[200, "text/html", 404], [404, "text/plain", 404], [200, "application/javascript", 200]]) {
      const result = await worker.fetch(new Request(`https://app.hookecho.io${path}`), {
        ASSETS: { fetch: async () => new Response("body", { status, headers: { "content-type": type } }) },
      });
      assert.equal(result.status, expected, path);
      if (expected === 404) assert.equal(result.headers.get("cache-control"), "no-store");
    }
  }
});

test("asset revalidation retains 304 responses", async () => {
  const result = await worker.fetch(new Request("https://app.hookecho.io/decode-bridge.js"), {
    ASSETS: { fetch: async () => new Response(null, { status: 304, headers: { etag: '"asset"' } }) },
  });
  assert.equal(result.status, 304);
  assert.equal(result.headers.get("etag"), '"asset"');
});

test("Web Push is unavailable without a binding and accepts settings only from the same origin", async () => {
  const origin = "https://app.hookecho.io";
  const requests = [];
  const bindings = {HOOK_ECHO_PUSH: {fetch: async request => {
    requests.push(request);
    return new Response(null, {status: 204});
  }}};
  const query = (path, env, options) => worker.fetch(new Request(origin + path, options), env);
  assert.equal((await query("/web-push/config", {})).status, 503);
  assert.equal((await query("/web-push/local-state", bindings)).status, 404);
  const body = "{}";
  for (const headers of [
    {"content-type": "application/json", origin: "https://example.test"},
    {"content-type": "text/plain", origin},
  ]) {
    assert.equal((await query("/web-push/subscription", bindings, {method: "PUT", headers, body})).status, 403);
  }
  assert.equal((await query("/web-push/subscription", bindings, {
    method: "PUT", headers: {"content-type": "application/json", origin}, body,
  })).status, 204);
  assert.equal(requests.length, 1);
  assert.equal(await requests[0].text(), body);
});

test('provider errors are not cached upstream or downstream', async () => {
  const original = globalThis.fetch;
  let hints;
  globalThis.fetch = async (_url, init) => {
    hints = init.cf;
    return new Response('limited', {status: 429, headers: {'retry-after': '15'}});
  };
  try {
    const result = await worker.fetch(new Request('https://app.hookecho.io/proxy/api.weather.gov/alerts'), {});
    assert.equal(hints.cacheTtlByStatus['201-599'], -1);
    assert.equal(result.status, 429);
    assert.equal(result.headers.get('cache-control'), 'no-store');
  } finally { globalThis.fetch = original; }
});
