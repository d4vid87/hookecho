import { replayCard } from "./replay-card.js";

const DOWNLOAD_FILES = [
  "HookEcho-x86_64.AppImage", "HookEcho-amd64.deb", "hookecho-windows-x86_64.zip",
  "HookEcho-x86_64.msi", "HookEcho-setup-x86_64.exe", "HookEcho-macos.zip", "HookEcho-arm64-v8a.apk",
];

export function selectDownload(releases, name) {
  if (!DOWNLOAD_FILES.includes(name)) return null;
  const complete = releases.filter(release => !release.draft && !release.prerelease &&
    !release.name?.startsWith("Deprecated ·") &&
    DOWNLOAD_FILES.every(file => release.assets?.some(asset => asset.name === file)));
  const stable = complete.filter(release => /^v\d+\.\d+\.\d+$/.test(release.tag_name));
  const current = release => release.assets.some(asset => asset.name === "SHA256SUMS");
  const selected = stable.find(current) ?? complete.find(current) ?? complete.find(release => release.tag_name === "latest");
  const asset = selected?.assets.find(asset => asset.name === name);
  return asset?.browser_download_url?.startsWith("https://github.com/d4vid87/hookecho/releases/download/") ? asset.browser_download_url : null;
}

export async function downloadRedirect(request) {
  const name = new URL(request.url).pathname.slice("/download-file/".length);
  if (!DOWNLOAD_FILES.includes(name)) return new Response("Not found", {status: 404});
  if (!["GET", "HEAD"].includes(request.method)) return new Response("Method not allowed", {status: 405});
  let destination;
  const init = {
    headers: {"User-Agent": "HookEcho downloads", "Accept": "application/vnd.github+json"},
    cf: {cacheTtl: 300, cacheEverything: true},
  };
  try {
    const latest = await fetch("https://api.github.com/repos/d4vid87/hookecho/releases/latest", init);
    if (latest.ok) {
      const release = await latest.json();
      if (release.assets?.some(asset => asset.name === "SHA256SUMS")) destination = selectDownload([release], name);
    }
  } catch { /* A release-list fallback can still provide a complete build. */ }
  if (!destination) {
    try {
      const list = await fetch("https://api.github.com/repos/d4vid87/hookecho/releases?per_page=30", init);
      if (list.ok) destination = selectDownload(await list.json(), name);
    } catch { /* The releases page remains usable when the API is unavailable. */ }
  }
  return new Response(null, {status: 302, headers: {location: destination ?? "https://github.com/d4vid87/hookecho/releases", "cache-control": "no-store"}});
}

export const GO_TARGETS = Object.freeze({
  web: "https://app.hookecho.io/",
  download: "/download/",
  android: "/download/#p-android",
  "hookecho-source": "https://github.com/d4vid87/hookecho",
  "hookecho-youtube": "https://www.youtube.com/channel/UCZRECVhcCwdr0Fm5Z0NUo7g",
  stormdesk: "/stormdesk/",
  "stormdesk-release": "https://github.com/d4vid87/stormdesk/releases/latest",
  "stormdesk-source": "https://github.com/d4vid87/stormdesk",
  "stormdesk-youtube": "https://www.youtube.com/channel/UCDgrO5Mn_mshCQukQm428lA",
});

export const GO_PLACEMENTS = new Set([
  "nav",
  "hero",
  "homepage",
  "stormdesk-hero",
  "stormdesk-final",
  "final",
  "footer",
  "bluesky",
  "mastodon",
  "discord",
  "facebook",
  "instagram",
  "youtube",
]);

const DESK_ACTIONS = Object.freeze({
  irrigation: "https://raw.githubusercontent.com/d4vid87/stormdesk/main/blueprints/automation/stormdesk/daily-rain-skip-irrigation.yaml",
  wind: "https://raw.githubusercontent.com/d4vid87/stormdesk/main/blueprints/automation/stormdesk/wind-gust-threshold.yaml",
  wallboard: "https://github.com/d4vid87/stormdesk/blob/main/docs/homeassistant.md#radar-card",
  addon: "https://github.com/d4vid87/stormdesk-addons",
  hacs: "https://github.com/d4vid87/ha-stormdesk",
  downloads: "https://mystormdesk.com/downloads",
});

function countClick(request, env, target, placement, method = "GET") {
  if (request.method !== method) return;
  const purpose = [request.headers.get("purpose"), request.headers.get("sec-purpose")].join(" ");
  const agent = request.headers.get("user-agent") ?? "";
  if (/prefetch|preview/i.test(purpose) ||
      /bot\b|spider|crawler|facebookexternalhit|mastodon|bluesky|linkpreview|discord|slack-imgproxy/i.test(agent)) return;
  try {
    env.CTA_ANALYTICS?.writeDataPoint({blobs: [target, placement], doubles: [1]});
  } catch {
    // Measurement must never stand between someone and the product.
  }
}

function dfwRedirect(request, env, url) {
  const [, , target, placement, extra] = url.pathname.split("/");
  if (extra !== undefined) return new Response("Not found", {status: 404});
  if (target === "dfw-sharing" && ["obs", "classroom"].includes(placement)) {
    if (request.method !== "POST") return new Response(null, {status: 405, headers: {allow: "POST"}});
    if (request.headers.get("origin") !== url.origin) return new Response(null, {status: 403});
    countClick(request, env, target, placement, "POST");
    return new Response(null, {status: 204, headers: {"cache-control": "no-store"}});
  }
  let location;
  if (target === "dfw-observation" && ["x", "signage"].includes(placement)) {
    location = "https://app.mystormdesk.com/lite/?lat=32.8998&lon=-97.0403&name=Dallas%E2%80%93Fort%20Worth";
  } else if (target === "dfw-replay" && placement === "x") {
    const scan = url.searchParams.get("scan");
    const lon = Number(url.searchParams.get("lon"));
    const lat = Number(url.searchParams.get("lat"));
    const date = new Date(scan);
    if (url.searchParams.size !== 3 || !Number.isFinite(+date) || scan !== date.toISOString() ||
        !(lon >= -98 && lon <= -96 && lat >= 32.4 && lat <= 33.5)) {
      return new Response("Invalid DFW replay", {status: 400});
    }
    location = `https://app.hookecho.io/#goto=KFWS,${lon},${lat},8,${scan},REF`;
  }
  if (!location) return new Response("Not found", {status: 404});
  if (!["GET", "HEAD"].includes(request.method)) return new Response(null, {status: 405, headers: {allow: "GET, HEAD"}});
  countClick(request, env, target, placement);
  return new Response(null, {status: 302, headers: {
    location, "cache-control": "private, no-store", "referrer-policy": "no-referrer",
  }});
}

export function deskRedirect(request, env) {
  const [, , target, placement, topic, extra] = new URL(request.url).pathname.split("/");
  if (extra !== undefined || !["site", "bluesky", "mastodon", "rss", "card"].includes(placement)) {
    return new Response("Not found", {status: 404});
  }
  let location;
  if (target === "desk-dashboard" && ["guide", "tour", "release"].includes(topic)) location = "https://app.mystormdesk.com/";
  else if (target === "desk-action" && Object.hasOwn(DESK_ACTIONS, topic)) location = DESK_ACTIONS[topic];
  if (!location) return new Response("Not found", {status: 404});
  if (!["GET", "HEAD"].includes(request.method)) return new Response("Method not allowed", {status: 405, headers: {allow: "GET, HEAD"}});
  countClick(request, env, `${target}-${topic}`, placement);
  return new Response(null, {status: 302, headers: {
    location, "cache-control": "private, no-store", "referrer-policy": "no-referrer",
  }});
}

export function trackedRedirect(request, env) {
  const url = new URL(request.url);
  const [, route, target, placement, extra] = url.pathname.split("/");
  if (route !== "go" || extra || !Object.hasOwn(GO_TARGETS, target) || !GO_PLACEMENTS.has(placement)) {
    return new Response("Not found", { status: 404 });
  }
  if (request.method !== "GET" && request.method !== "HEAD") {
    return new Response("Method not allowed", { status: 405, headers: { allow: "GET, HEAD" } });
  }

  const edition = target === "web" && /^\d{4}-\d{2}-\d{2}$/.test(url.searchParams.get("slot") ?? "");
  countClick(request, env, edition ? "editorial-release" : target, placement);

  return new Response(null, {
    status: 302,
    headers: {
      location: new URL(GO_TARGETS[target], url).toString(),
      "cache-control": "private, no-store",
      "referrer-policy": "no-referrer",
    },
  });
}

async function educationRedirect(request, env) {
  const url = new URL(request.url);
  const [, , target, placement, slug, extra] = url.pathname.split("/");
  if (!["education-tip", "education-replay"].includes(target) ||
      !["bluesky", "mastodon", "lesson", "card", "rss"].includes(placement) ||
      !/^[a-z0-9-]+$/.test(slug ?? "") || extra !== undefined) {
    return new Response("Not found", {status: 404});
  }
  if (!["GET", "HEAD"].includes(request.method)) {
    return new Response("Method not allowed", {status: 405, headers: {allow: "GET, HEAD"}});
  }

  let link;
  try {
    const manifest = await env.ASSETS.fetch(new Request(new URL("/radar-education.json", url)));
    if (!manifest.ok) throw new Error("archive manifest unavailable");
    const cases = await manifest.json();
    if (Object.hasOwn(cases, slug)) link = cases[slug].link;
  } catch {
    return new Response("Radar archive temporarily unavailable", {status: 503});
  }
  if (!link?.startsWith("https://app.hookecho.io/#goto=")) {
    return new Response("Not found", {status: 404});
  }
  countClick(request, env, target, placement);
  return new Response(null, {status: 302, headers: {
    location: link, "cache-control": "private, no-store", "referrer-policy": "no-referrer",
  }});
}

// Advanced-mode Pages worker. Host redirects, aggregate CTA counts and rough location for the
// nearest-radar label live here; every other request falls through to the static site.
export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.hostname.startsWith("www.")) {
      url.hostname = url.hostname.slice(4);
      return Response.redirect(url.toString(), 301);
    }
    if (url.pathname === `/${"weather" + "desk"}/`) {
      url.pathname = "/stormdesk/";
      return Response.redirect(url.toString(), 301);
    }
    if (url.pathname === "/radar/klix/" || url.pathname === "/radar/klix") {
      url.pathname = "/radar/khdc/";
      return Response.redirect(url.toString(), 301);
    }
    if (url.pathname === "/go/replay/card" || url.pathname === "/replay-card.jpg") return replayCard(request, env);
    if (url.pathname.startsWith("/go/desk-")) return deskRedirect(request, env);
    if (url.pathname.startsWith("/go/education-")) return educationRedirect(request, env);
    if (url.pathname.startsWith("/go/dfw-")) return dfwRedirect(request, env, url);
    if (url.pathname.startsWith("/go/")) return trackedRedirect(request, env);
    if (url.pathname.startsWith("/download-file/")) return downloadRedirect(request);
    if (url.pathname === "/api/place") {
      const q = url.searchParams.get("q")?.trim() ?? "";
      if (request.method !== "GET" || !q || q.length > 120) return new Response("Invalid place search", { status: 400 });
      const upstream = new URL("https://nominatim.openstreetmap.org/search");
      upstream.search = new URLSearchParams({ q, format: "json", limit: "5", countrycodes: "us", addressdetails: "1" }).toString();
      try {
        const result = await fetch(upstream, {
          headers: { "User-Agent": "hookecho (github.com/d4vid87/hookecho, davidmay87@gmail.com)" },
          cf: { cacheTtl: 3600, cacheEverything: true },
        });
        if (!result.ok) throw new Error(`Geocoder ${result.status}`);
        const matches = await result.json();
        if (!matches.length) return new Response("Place not found", { status: 404 });
        return Response.json(matches.map(match => {
          const a = match.address ?? {};
          const city = a.city ?? a.town ?? a.village ?? a.hamlet ?? a.municipality ?? a.county;
          const street = [a.house_number, a.road].filter(Boolean).join(" ");
          const label = [street, city, a.state, a.postcode].filter(Boolean).join(", ") || match.display_name;
          return { label, address: match.display_name || label, lat: Number(match.lat), lon: Number(match.lon) };
        }).filter(match => Number.isFinite(match.lat) && Number.isFinite(match.lon)), { headers: { "cache-control": "public, max-age=3600" } });
      } catch {
        return new Response("Place search unavailable", { status: 502 });
      }
    }
    if (url.pathname === "/geo.json") {
      const { latitude, longitude, city } = request.cf ?? {};
      const body =
        latitude && longitude
          ? JSON.stringify({ lon: +longitude, lat: +latitude, city: city ?? null })
          : "null";
      return new Response(body, {
        headers: { "content-type": "application/json", "cache-control": "private, no-store" },
      });
    }
    return env.ASSETS.fetch(request);
  },
};
