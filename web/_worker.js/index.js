// The CORS proxy as a Cloudflare Pages Worker. The checks and the allowlist live in
// proxy-core.js; this file is only the Pages wiring —
// static assets through `env.ASSETS`, and Cloudflare's own cache hints on the upstream fetch.
//
// This is a `_worker.js/` directory rather than a single file on purpose: Pages only bundles
// imported modules in the directory form.

import { cacheSeconds, handleProxy } from "./proxy-core.js";
import { handleRegionalRadar } from "./regional-radar.js";

// Cloudflare normalizes Accept-Encoding. Check the browser's actual offer
// before sending an already encoded stream, including when br has weight 0.
const compressible = /^\/dist\/(?:(?:hookecho|lite)_bg-[a-f0-9]{8}\.wasm|font-[\w-]+-[a-f0-9]{8}\.ttf)$/;
function varyEncoding(headers) {
  if (!/(?:^|,)\s*(?:accept-encoding|\*)\s*(?:,|$)/i.test(headers.get("vary") || "")) {
    headers.append("vary", "Accept-Encoding");
  }
}

async function compressedAsset(request, url, assets) {
  if (request.method !== "GET" || request.headers.has("range") ||
      request.headers.has("if-none-match") || request.headers.has("if-modified-since")) return;
  const encodings = request.cf?.clientAcceptEncoding ?? request.headers.get("accept-encoding") ?? "";
  if (!encodings.split(",").some(item => {
    const match = item.trim().match(/^br(?:\s*;\s*q\s*=\s*(\d+(?:\.\d*)?))?$/i);
    return match && (match[1] === undefined || (+match[1] > 0 && +match[1] <= 1));
  })) return;

  // Fetch the static artifact without forwarding client headers or cookies.
  // On a partial deployment, let Pages serve the original file as usual.
  const sidecar = new URL(url.pathname + ".br", url.origin);
  const response = await assets.fetch(new Request(sidecar, {
    headers: { "accept-encoding": "identity" },
  })).catch(() => null);
  if (response?.status !== 200 || !response.body || response.headers.has("content-encoding") ||
      !response.headers.get("content-type")?.startsWith("application/octet-stream")) {
    await response?.body?.cancel();
    return;
  }
  const headers = new Headers(response.headers);
  headers.set("content-type", url.pathname.endsWith(".wasm") ? "application/wasm" : "font/ttf");
  headers.set("content-encoding", "br");
  varyEncoding(headers);
  headers.set("cache-control", "public, max-age=31536000, immutable, no-transform");
  // Conditional and range requests use the original, which has a different validator.
  headers.delete("etag");
  headers.delete("last-modified");
  headers.delete("accept-ranges");
  return new Response(response.body, { encodeBody: "manual", headers });
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname.startsWith("/web-push/")) {
      const unavailable = status => new Response(null, {status, headers: {"cache-control": "private, no-store"}});
      if (!["/web-push/config", "/web-push/subscription", "/web-push/current"].includes(url.pathname)) return unavailable(404);
      if (url.pathname === "/web-push/subscription" &&
          (request.headers.get("origin") !== url.origin ||
           request.headers.get("content-type")?.split(";")[0] !== "application/json")) return unavailable(403);
      if (!env.HOOK_ECHO_PUSH) return unavailable(503);
      return env.HOOK_ECHO_PUSH.fetch(request);
    }
    if (url.pathname.startsWith("/regional-radar/")) return handleRegionalRadar(request, env);
    // The visitor's rough position, straight off the edge, so the app can open on the nearest
    // radar. Never cached — it is a
    // different answer for every visitor.
    if (url.pathname === "/geo.json") {
      const { latitude, longitude } = request.cf ?? {};
      const body = latitude && longitude ? JSON.stringify([+longitude, +latitude]) : "null";
      return new Response(body, {
        headers: { "content-type": "application/json", "cache-control": "private, no-store" },
      });
    }
    if (!url.pathname.startsWith("/proxy/")) {
      const negotiated = compressible.test(url.pathname);
      if (negotiated) {
        const encoded = await compressedAsset(request, url, env.ASSETS);
        if (encoded) return encoded;
      }
      const response = await env.ASSETS.fetch(request);
      // Never cache Pages' HTML fallback (or a missing file) as immutable executable code.
      const type = response.headers.get("content-type") || "";
      const executable = url.pathname.startsWith("/dist/") || url.pathname.startsWith("/vendor/") || url.pathname === "/video-player.js";
      if (response.status >= 400 || (response.status === 200 && executable && type.includes("text/html"))) {
        return new Response("Asset not found", { status: 404, headers: { "cache-control": "no-store" } });
      }
      if (negotiated) {
        // Caches need the same key on the original representation and on 304s.
        const original = new Response(response.body, response);
        varyEncoding(original.headers);
        return original;
      }
      return response;
    }
    return handleProxy(request, {
      fetchInit: (host, search, range, path) => ({ cf: range
        ? { cacheTtl: 0, cacheEverything: false }
        : { cacheTtl: cacheSeconds(host, search, path), cacheEverything: true,
            cacheTtlByStatus: { "201-599": -1 } } }),
      // The browser gets the same TTL the edge is holding the bytes for — one policy, stated
      // once in `cacheSeconds`, so a proxied response can be reused without asking us again.
      extraHeaders: (host, search, path) => ({
        "cache-control": `public, max-age=${cacheSeconds(host, search, path)}`,
      }),
    });
  },
};
