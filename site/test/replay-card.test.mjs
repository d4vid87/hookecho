import assert from "node:assert/strict";
import { test } from "node:test";
import worker from "../public/_worker.js";

const origin = "https://hookecho.io";
const archive = {
  "moore-2013": { watch: "/watch/moore-2013/", media: "/education/moore-2013.jpg" },
  "joplin-2011": { watch: "/storms/joplin-2011/", media: "/education/joplin-2011.jpg" },
};
const env = {
  ASSETS: { fetch: async (request) => {
    const path = new URL(request.url).pathname;
    if (path === "/radar-education.json") return Response.json(archive);
    return new Response(request.method === "HEAD" ? null : path, { headers: { "content-type": "image/jpeg" } });
  } },
};

test("the share card follows the latest published allowlisted replay and uses its image", async (t) => {
  t.mock.method(globalThis, "fetch", async () => Response.json({ slug: "joplin-2011", day: "2026-12-01" }));
  const link = await worker.fetch(new Request(`${origin}/go/replay/card`), env);
  assert.equal(link.status, 302);
  assert.equal(link.headers.get("location"), `${origin}/storms/joplin-2011/?from=card`);
  const image = await worker.fetch(new Request(`${origin}/replay-card.jpg`), env);
  assert.equal(image.headers.get("content-type"), "image/jpeg");
  assert.equal(await image.text(), "/education/joplin-2011.jpg");
  const head = await worker.fetch(new Request(`${origin}/replay-card.jpg`, { method: "HEAD" }), env);
  assert.equal(head.status, 200);
  assert.equal(await head.text(), "");
});

test("the share card falls back to Moore if current publication state is absent or unrecognized", async (t) => {
  t.mock.method(globalThis, "fetch", async () => Response.json({ slug: "constructor", day: "2026-12-01" }));
  const request = new Request(`${origin}/go/replay/card`);
  assert.equal((await worker.fetch(request, env)).headers.get("location"), `${origin}/watch/moore-2013/?from=card`);
  t.mock.restoreAll();
  t.mock.method(globalThis, "fetch", async () => { throw new Error("state unavailable"); });
  assert.equal((await worker.fetch(request, env)).headers.get("location"), `${origin}/watch/moore-2013/?from=card`);
  assert.equal((await worker.fetch(new Request(request.url, { method: "POST" }), env)).status, 405);
});
