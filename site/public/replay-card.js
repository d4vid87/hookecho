const STATE = "https://raw.githubusercontent.com/d4vid87/hookecho/promotion-state/state/latest-hookecho.json";
const MOORE = { watch: "/watch/moore-2013/", media: "/education/moore-2013.jpg" };

async function currentReplay(request, env) {
  try {
    const state = await fetch(STATE, {
      cf: { cacheTtlByStatus: { "200-299": 300, "404": 60, "500-599": 0 } },
      signal: AbortSignal.timeout(2500),
    });
    if (!state.ok) return MOORE;
    const { slug, day } = await state.json();
    if (typeof slug !== "string" || !/^[a-z0-9-]+$/.test(slug) ||
        typeof day !== "string" || !/^\d{4}-\d\d-\d\d$/.test(day)) return MOORE;
    const manifest = await env.ASSETS.fetch(new Request(new URL("/radar-education.json", request.url)));
    if (!manifest.ok) return MOORE;
    const cases = await manifest.json();
    if (!Object.hasOwn(cases, slug)) return MOORE;
    const { watch, media } = cases[slug];
    if ((watch === `/watch/${slug}/` || watch === `/storms/${slug}/`) && media === `/education/${slug}.jpg`) {
      return { watch, media };
    }
  } catch {
    // The original share card is available from the static site even when GitHub is down.
  }
  return MOORE;
}

export async function replayCard(request, env) {
  if (!["GET", "HEAD"].includes(request.method)) {
    return new Response("Method not allowed", { status: 405, headers: { allow: "GET, HEAD" } });
  }
  const { watch, media } = await currentReplay(request, env);
  if (new URL(request.url).pathname === "/go/replay/card") {
    const location = new URL(watch, request.url);
    location.searchParams.set("from", "card");
    return new Response(null, { status: 302, headers: { location: location.href, "cache-control": "private, no-store" } });
  }

  const image = await env.ASSETS.fetch(new Request(new URL(media, request.url), { method: request.method }));
  const headers = new Headers(image.headers);
  if (image.ok) headers.set("cache-control", "public, max-age=300");
  return new Response(request.method === "HEAD" ? null : image.body, { status: image.status, headers });
}
