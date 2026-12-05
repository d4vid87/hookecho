// The CORS proxy as a Cloudflare Pages Worker. The checks and the allowlist live in
// proxy-core.js; this file is only the Pages wiring —
// static assets through `env.ASSETS`, and Cloudflare's own cache hints on the upstream fetch.
//
// This is a `_worker.js/` directory rather than a single file on purpose: Pages only bundles
// imported modules in the directory form.

import { cacheSeconds, handleProxy } from "./proxy-core.js";
import { handleRegionalRadar } from "./regional-radar.js";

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
      const response = await env.ASSETS.fetch(request);
      // Never cache Pages' HTML fallback (or a missing file) as immutable executable code.
      const type = response.headers.get("content-type") || "";
      const executable = url.pathname.startsWith("/dist/") || url.pathname.startsWith("/vendor/") || url.pathname === "/video-player.js";
      if (response.status >= 400 || (response.status === 200 && executable && type.includes("text/html"))) {
        return new Response("Asset not found", { status: 404, headers: { "cache-control": "no-store" } });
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
