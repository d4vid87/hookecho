import test from "node:test";
import assert from "node:assert/strict";
import worker from "./index.js";
import {brotliCompressSync, brotliDecompressSync} from "node:zlib";

test("compressed assets keep streaming MIME, cache policy and identical bytes", async () => {
  const raw = Buffer.from("radar payload");
  for (const [name, type] of [["hookecho_bg-a13245ed.wasm", "application/wasm"],
    ["lite_bg-12345678.wasm", "application/wasm"], ["font-NotoEmoji-Regular-abcdef12.ttf", "font/ttf"]]) {
    const url = "https://app.hookecho.io/dist/" + name;
    const request = new Request(url + "?v=2", {headers: {cookie: "private", "accept-encoding": "gzip"}});
    request.cf = {clientAcceptEncoding: "gzip, BR; q=0.75, zstd"};
    const seen = [];
    const result = await worker.fetch(request, {ASSETS: {fetch: async req => {
      seen.push([req.url, req.headers.get("cookie"), req.headers.get("accept-encoding")]);
      return new Response(brotliCompressSync(raw), {headers: {
        "content-type": "application/octet-stream", "access-control-allow-origin": "*", etag: "encoded",
      }});
    }}});
    assert.deepEqual(seen, [[url + ".br", null, "identity"]]);
    assert.equal(result.headers.get("content-encoding"), "br");
    assert.equal(result.headers.get("content-type"), type);
    assert.equal(result.headers.get("vary"), "Accept-Encoding");
    assert.equal(result.headers.get("access-control-allow-origin"), "*");
    assert.equal(result.headers.get("etag"), null);
    assert.match(result.headers.get("cache-control"), /immutable/);
    assert.deepEqual(brotliDecompressSync(await result.arrayBuffer()), raw);
  }
});

test("only eligible requests fetch a sidecar, and missing or invalid sidecars fall back", async () => {
  const wasm = "https://app.hookecho.io/dist/hookecho_bg-12345678.wasm";
  for (const [url, encoding, headers, method] of [
    [wasm, ""], [wasm, "gzip"], [wasm, "br;q=0, gzip"], [wasm, "br; q=0.000"],
    [wasm, "br", {range: "bytes=0-1"}], [wasm, "br", {"if-none-match": "*"}],
    [wasm, "br", {}, "HEAD"], [wasm.replace("12345678", "latest"), "br"],
  ]) {
    const request = new Request(url, {method, headers: {"accept-encoding": "gzip, br", ...headers}});
    request.cf = {clientAcceptEncoding: encoding};
    const seen = [];
    const result = await worker.fetch(request, {ASSETS: {fetch: async req => {
      seen.push(req.url);
      return new Response("original", {headers: {vary: "Origin"}});
    }}});
    assert.deepEqual(seen, [url]);
    assert.equal(result.headers.get("vary"), url === wasm ? "Origin, Accept-Encoding" : "Origin");
  }
  for (const failure of [new Response("missing", {status: 404}), new Response("page", {
    headers: {"content-type": "text/html"},
  }), new Response("double", {headers: {"content-type": "application/octet-stream", "content-encoding": "gzip"}}), null]) {
    const request = new Request(wasm, {headers: {"accept-encoding": "gzip, br"}});
    const result = await worker.fetch(request, {ASSETS: {fetch: async req => {
      if (req.url === wasm) return new Response("original");
      if (!failure) throw new Error("unavailable");
      return failure;
    }}});
    assert.equal(await result.text(), "original");
  }
});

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
  for (const path of ["/decode-bridge.js", "/dist/hookecho_bg-12345678.wasm"]) {
    const result = await worker.fetch(new Request("https://app.hookecho.io" + path,
      {headers: {"if-none-match": '"asset"', "accept-encoding": "br"}}), {
      ASSETS: { fetch: async () => new Response(null, { status: 304,
        headers: { etag: '"asset"', vary: "Accept-Encoding" } }) },
    });
    assert.equal(result.status, 304);
    assert.equal(result.headers.get("etag"), '"asset"');
    assert.equal(result.headers.get("vary"), "Accept-Encoding");
  }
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
