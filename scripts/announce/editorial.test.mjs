import assert from "node:assert/strict";
import test from "node:test";
import { focusFormat, radarEdition, nextDeskEdition, postDay } from "./editorial.mjs";

const records = [
  {id: "rain", format: "guide", url: "https://mystormdesk.com/guides/rain/", image: "https://mystormdesk.com/images/rain.jpg", title: "Rain", description: "Test the rain gauge.", alt: "Demo weather"},
  {id: "tour", format: "video", url: "https://mystormdesk.com/watch/", image: "https://mystormdesk.com/images/tour.jpg", title: "Tour", description: "Explore the dashboard.", alt: "Demo weather"},
];

test("editorial calendar supports the three weekday slots and freezes retries within the UTC day", () => {
  assert.equal(postDay("2026-12-03T19:00:00Z"), "2026-12-03");
  assert.equal(postDay("2026-12-04"), null);
  assert.equal(postDay("2026-11-28"), null);
});

test("distinct editorial items skip previously used topics and disallow off-site destinations", () => {
  const first = nextDeskEdition("2026-12-03", records, new Set());
  assert.equal(first.slug, "rain");
  assert.equal(nextDeskEdition("2026-12-10", records, new Set([first.edition])).format, "tour");
  assert.equal(nextDeskEdition("2026-12-17", [ {...records[0], url: "https://other.example/"} ], new Set()), null);
});

test("an archived case can return with a different lesson and cannot repeat it twice", () => {
  const first = radarEdition("2026-12-01", new Set());
  const afterCatalog = radarEdition("2027-03-02", new Set([first.edition]));
  assert(afterCatalog);
  assert.notEqual(afterCatalog.text, first.text);
  assert.notEqual(afterCatalog.edition, first.edition);
  assert.equal(radarEdition("2026-12-03", new Set()), null);
});

test("DFW can favor a replay after the pilot without counting sharing actions as app opens", () => {
  const rows = [
    {target: "education-tip", placement: "bluesky", clicks: 3},
    {target: "education-replay", placement: "mastodon", clicks: 1},
    {target: "dfw-replay", placement: "x", clicks: 5},
    {target: "dfw-sharing", placement: "obs", clicks: 90},
  ];
  const targets = ["education-tip", "education-replay"];
  assert.equal(focusFormat(rows, targets), "tip");
  assert.equal(focusFormat(rows, targets, 1, {"education-replay": "dfw-replay"}), "replay");
});

test("restart keeps a successful receipt and retries only the failed channel", async () => {
  const { deliverEditorial } = await import("./post.mjs");
  const campaign = nextDeskEdition("2026-12-03", records, new Set());
  let durable = {};
  let latest;
  const attempts = [];
  const channels = ["bluesky", "mastodon"];
  const session = () => ({
    entries: structuredClone(durable),
    write: async (file, value) => {
      if (file === "editions.json") durable = structuredClone(value);
      else latest = {file, value};
    },
  });
  await assert.rejects(deliverEditorial(campaign, "unused", channels, session(), async (_, channel) => {
    attempts.push(channel);
    if (channel === "mastodon") throw Error("Service unavailable");
    return "https://example.social/bluesky";
  }), /Service unavailable/);
  await deliverEditorial(campaign, "unused", channels, session(), async (_, channel) => {
    attempts.push(channel);
    return "https://example.social/mastodon";
  });
  assert.deepEqual(attempts, ["bluesky", "mastodon", "mastodon"]);
  assert.deepEqual(Object.keys(durable[campaign.day].receipts), channels);
  assert.deepEqual(latest, {file: "latest-stormdesk.json", value: {slug: "rain", day: "2026-12-03"}});
});

test("StormDesk conversions count clicks after the guide, including channel and format", async () => {
  const { deskRedirect } = await import("../../site/public/_worker.js");
  const points = [];
  const env = {CTA_ANALYTICS: {writeDataPoint: point => points.push(point.blobs)}};
  const url = "https://hookecho.io/go/desk-dashboard/mastodon/guide";
  const open = init => deskRedirect(new Request(url, init), env);
  assert.equal(open().headers.get("location"), "https://app.mystormdesk.com/");
  open({method: "HEAD"});
  open({headers: {"user-agent": "Mastodon preview"}});
  open({headers: {"sec-purpose": "prefetch"}});
  assert.deepEqual(points, [["desk-dashboard-guide", "mastodon"]]);
  assert.equal(deskRedirect(new Request(url.replace("/guide", "/__proto__")), env).status, 404);
});
